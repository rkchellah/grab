//! The download core against the real aria2 and a small server on this PC.
//! Run `npm run fetch:aria2` first.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tauri::async_runtime::block_on;

use super::manager::Message;
use super::model::{Download, DownloadState, Update};
use super::{Core, GrabError, random_hex};

/// A temporary folder, removed afterwards.
pub struct Folder {
    pub path: PathBuf,
}

impl Folder {
    pub fn new() -> Folder {
        let path = std::env::temp_dir().join(format!("grab-test-{}", random_hex(8).unwrap()));
        fs::create_dir(&path).unwrap();
        Folder { path }
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.path)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Cut {
    None,
    /// No size given, and the connection is reset part way.
    Reset,
    /// Chunked, closed before the last chunk.
    Chunked,
    /// The size is given, and the connection closes early.
    Short,
    /// As `Short`, but only for the first big request.
    ShortOnce,
}

#[derive(Clone)]
struct Served {
    body: Arc<Vec<u8>>,
    ranges: bool,
    status: u16,
    disposition: Option<&'static str>,
    etag: &'static str,
    cut: Cut,
    /// Answers every request with a sign-in page, as public Wi-Fi does.
    login: bool,
    /// Pause after each 32 KiB, to leave time to act on a running download.
    slow: Duration,
}

struct Server {
    address: String,
    served: Arc<Mutex<Served>>,
    /// The `Range` header of every request, or "" without one.
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn new(size: usize) -> Server {
        let mut body = vec![0; size];
        getrandom::fill(&mut body).unwrap();
        let served = Arc::new(Mutex::new(Served {
            body: Arc::new(body),
            ranges: true,
            status: 200,
            disposition: None,
            etag: "\"one\"",
            cut: Cut::None,
            login: false,
            slow: Duration::ZERO,
        }));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (shared, log) = (served.clone(), asked.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (shared, log) = (shared.clone(), log.clone());
                thread::spawn(move || answer(stream, &shared, &log));
            }
        });
        Server {
            address,
            served,
            asked,
        }
    }

    fn set(&self, change: impl FnOnce(&mut Served)) {
        change(&mut self.served.lock().unwrap());
    }

    fn link(&self, path: &str) -> String {
        format!("{}/{path}", self.address)
    }

    fn body(&self) -> Arc<Vec<u8>> {
        self.served.lock().unwrap().body.clone()
    }
}

fn answer(mut stream: TcpStream, served: &Mutex<Served>, asked: &Mutex<Vec<String>>) {
    // Stop one byte short of the end of the request. Closing with that byte
    // unread is what makes Windows reset the connection.
    let mut request = Vec::new();
    let mut byte = [0];
    while !request.ends_with(b"\r\n\r") {
        if stream.read_exact(&mut byte).is_err() {
            return;
        }
        request.push(byte[0]);
    }
    let request = String::from_utf8_lossy(&request).to_ascii_lowercase();
    let range = request
        .lines()
        .find_map(|line| line.strip_prefix("range: bytes="))
        .unwrap_or_default()
        .to_string();
    asked.lock().unwrap().push(range.clone());

    let mut now = served.lock().unwrap().clone();
    if now.cut != Cut::Reset {
        let _ = stream.read_exact(&mut byte);
    }
    if now.login {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n<html>please log in</html>");
        return;
    }
    if now.status != 200 {
        let head = format!(
            "HTTP/1.1 {} No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            now.status
        );
        let _ = stream.write_all(head.as_bytes());
        return;
    }

    let size = now.body.len();
    let wanted = range
        .split_once('-')
        .filter(|_| now.ranges)
        .and_then(|(first, last)| {
            let first: usize = first.parse().ok()?;
            let last = last
                .parse()
                .map_or(size, |last: usize| (last + 1).min(size));
            (first < size).then_some((first, last))
        });
    let (first, last) = wanted.unwrap_or((0, size));
    if now.cut == Cut::ShortOnce && last - first > 1 {
        served.lock().unwrap().cut = Cut::None;
        now.cut = Cut::Short;
    }

    let mut head = match wanted {
        Some(_) => format!(
            "HTTP/1.1 206 Partial\r\nContent-Range: bytes {first}-{}/{size}\r\n",
            last - 1
        ),
        None => "HTTP/1.1 200 OK\r\n".to_string(),
    };
    match now.cut {
        Cut::Reset => {}
        Cut::Chunked => head.push_str("Transfer-Encoding: chunked\r\n"),
        _ => head.push_str(&format!("Content-Length: {}\r\n", last - first)),
    }
    if let Some(disposition) = now.disposition {
        head.push_str(&format!("Content-Disposition: {disposition}\r\n"));
    }
    head.push_str(&format!("ETag: {}\r\nConnection: close\r\n\r\n", now.etag));
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }

    let part = &now.body[first..last];
    // A cut never applies to the one byte that `check_link` asks for.
    let end = match now.cut {
        Cut::None => part.len(),
        _ if part.len() == 1 => 1,
        _ => part.len() / 3,
    };
    if now.cut == Cut::Chunked {
        let _ = write!(stream, "{end:x}\r\n");
    }
    for piece in part[..end].chunks(32 * 1024) {
        if stream.write_all(piece).is_err() {
            return;
        }
        thread::sleep(now.slow);
    }
    if now.cut == Cut::Chunked {
        let _ = stream.write_all(b"\r\n");
    }
    if now.cut == Cut::Reset {
        // Let the bytes arrive before the reset discards what is queued.
        thread::sleep(Duration::from_millis(500));
    }
}

const MIB: usize = 1024 * 1024;

fn aria2() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries/aria2c.exe");
    assert!(path.is_file(), "run `npm run fetch:aria2` first");
    path
}

fn core(folder: &Folder) -> Core {
    Core::new(aria2(), folder.path.clone()).unwrap()
}

async fn list(core: &Core) -> Vec<Download> {
    let (send, receive) = mpsc::channel();
    core.watch(Box::new(move |update| {
        let _ = send.send(update);
    }))
    .await
    .unwrap();
    match receive.try_recv().unwrap() {
        Update::List { downloads } => downloads,
        other => panic!("expected the list, got {other:?}"),
    }
}

async fn wait(core: &Core, what: &str, done: impl Fn(&Download) -> bool) -> Download {
    let start = Instant::now();
    loop {
        let downloads = list(core).await;
        if let Some(download) = downloads.iter().find(|download| done(download)) {
            return download.clone();
        }
        assert!(
            start.elapsed() < Duration::from_secs(40),
            "never {what}: {downloads:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn finished(core: &Core) -> Download {
    wait(core, "finished", |d| {
        matches!(d.state, DownloadState::Finished { .. })
    })
    .await
}

async fn failed(core: &Core) -> (Download, GrabError) {
    let download = wait(core, "failed", |d| {
        matches!(d.state, DownloadState::Failed { .. })
    })
    .await;
    let DownloadState::Failed { error } = download.state.clone() else {
        unreachable!()
    };
    (download, error)
}

async fn part_way(core: &Core) -> Download {
    wait(core, "part way", |d| d.received_bytes > 256 * 1024).await
}

async fn start(core: &Core, link: String) -> super::model::LinkCheck {
    let check = core.check_link(link).await.unwrap();
    core.add(check.check_id.clone()).await.unwrap();
    check
}

#[test]
fn a_finished_file_is_identical_and_came_over_several_connections() {
    block_on(async {
        let (server, folder) = (Server::new(8 * MIB), Folder::new());
        let core = core(&folder);
        let check = start(&core, server.link("files/big%20file.bin")).await;
        assert_eq!(check.name, "big file.bin");
        assert_eq!(check.total_bytes, Some(8 * MIB as u64));
        assert!(check.can_resume && check.taken_name.is_none());

        let done = finished(&core).await;
        assert_eq!(folder.names(), ["big file.bin"]);
        assert!(fs::read(folder.path.join("big file.bin")).unwrap() == *server.body());
        let mark = folder.path.join("big file.bin:Zone.Identifier");
        assert_eq!(
            fs::read_to_string(mark).unwrap(),
            "[ZoneTransfer]\r\nZoneId=3\r\n"
        );
        assert_eq!(done.received_bytes, 8 * MIB as u64);
        assert_eq!(done.pieces, Some(vec![true; 60]));
        let starts = server
            .asked
            .lock()
            .unwrap()
            .iter()
            .filter(|range| !range.is_empty() && *range != "0-0")
            .count();
        assert!(starts > 1, "one connection only");

        assert_eq!(
            core.file_to_show(done.id.clone()).await.unwrap(),
            folder.path.join("big file.bin")
        );
        assert_eq!(
            core.remove(done.id.clone()).await,
            Err(GrabError::OutOfDate)
        );
        assert_eq!(core.pause(done.id.clone()).await, Err(GrabError::OutOfDate));
        fs::remove_file(folder.path.join("big file.bin")).unwrap();
        assert_eq!(
            core.file_to_show(done.id).await,
            Err(GrabError::FileMissing)
        );
        core.shutdown().await;
    });
}

#[test]
fn a_paused_download_resumes_where_it_stopped() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;

        core.pause(id.clone()).await.unwrap();
        let paused = list(&core).await.remove(0);
        assert!(matches!(paused.state, DownloadState::Paused { .. }));
        assert!(paused.received_bytes > 0 && paused.received_bytes < 4 * MIB as u64);
        assert!(paused.pieces.unwrap().contains(&false));

        server.set(|s| s.slow = Duration::ZERO);
        server.asked.lock().unwrap().clear();
        core.resume(id).await.unwrap();
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.bin")).unwrap() == *server.body());
        // Continued, not begun again: nothing asked for the start of the file.
        let asked = server.asked.lock().unwrap().clone();
        assert!(
            !asked
                .iter()
                .any(|range| range.is_empty() || range.starts_with("0-") && range != "0-0"),
            "{asked:?}"
        );
        core.shutdown().await;
    });
}

#[test]
fn a_server_without_ranges_cannot_pause_and_starts_again() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        server.set(|s| {
            s.ranges = false;
            s.slow = Duration::from_millis(40);
        });
        let core = core(&folder);
        let check = start(&core, server.link("a.iso")).await;
        assert!(!check.can_resume);

        let id = part_way(&core).await.id;
        assert_eq!(core.pause(id.clone()).await, Err(GrabError::OutOfDate));
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.iso")).unwrap() == *server.body());

        server.set(|s| {
            s.cut = Cut::Short;
            s.slow = Duration::ZERO;
        });
        start(&core, server.link("b.iso")).await;
        let (download, error) = failed(&core).await;
        assert_eq!(error, GrabError::Network);
        server.set(|s| s.cut = Cut::None);
        core.resume(download.id).await.unwrap();
        wait(&core, "finished again", |d| {
            d.name == "b.iso" && matches!(d.state, DownloadState::Finished { .. })
        })
        .await;
        assert!(fs::read(folder.path.join("b.iso")).unwrap() == *server.body());
        assert_eq!(folder.names(), ["a.iso", "b.iso"]);
        core.shutdown().await;
    });
}

#[test]
fn a_dropped_connection_is_retried_when_the_server_allows_ranges() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.cut = Cut::ShortOnce);
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.bin")).unwrap() == *server.body());
        core.shutdown().await;
    });
}

#[test]
fn a_download_that_is_cut_off_does_not_look_finished() {
    block_on(async {
        for cut in [Cut::Reset, Cut::Chunked, Cut::Short] {
            let (server, folder) = (Server::new(3 * MIB), Folder::new());
            server.set(|s| {
                s.ranges = false;
                s.cut = cut;
            });
            let core = core(&folder);
            start(&core, server.link("cut.bin")).await;
            let (download, error) = failed(&core).await;
            assert_eq!(error, GrabError::Network);
            assert!(!folder.names().contains(&"cut.bin".to_string()));

            core.remove(download.id).await.unwrap();
            assert!(folder.names().is_empty(), "{:?}", folder.names());
            core.shutdown().await;
        }
    });
}

#[test]
fn refusals_and_bad_links_say_why() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        for link in [
            "",
            "not a link",
            "ftp://example.org/a",
            "file:///C:/a",
            "magnet:?xt=a",
        ] {
            let found = core.check_link(link.to_string()).await;
            assert_eq!(found.unwrap_err(), GrabError::InvalidLink, "{link}");
        }
        for (status, error) in [
            (401, GrabError::AccessDenied),
            (403, GrabError::AccessDenied),
            (404, GrabError::NotFound),
            (410, GrabError::NotFound),
            (500, GrabError::Server),
        ] {
            server.set(|s| s.status = status);
            assert_eq!(core.check_link(server.link("a")).await.unwrap_err(), error);
        }
        let nowhere = core.check_link("http://127.0.0.1:1/a".to_string()).await;
        assert_eq!(nowhere.unwrap_err(), GrabError::Network);

        // Refused after the check, so that aria2 is the one to hear it.
        for (status, error) in [
            (401, GrabError::AccessDenied),
            (403, GrabError::AccessDenied),
            (404, GrabError::NotFound),
        ] {
            server.set(|s| s.status = 200);
            let check = core.check_link(server.link("a")).await.unwrap();
            server.set(|s| s.status = status);
            core.add(check.check_id).await.unwrap();
            let (download, found) = failed(&core).await;
            assert_eq!(found, error, "for {status}");
            core.remove(download.id).await.unwrap();
        }
        assert!(folder.names().is_empty());
        core.shutdown().await;
    });
}

#[test]
fn a_hostile_name_stays_in_the_folder() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.disposition = Some("attachment; filename=\"..\\\\..\\\\CON\"; filename*=UTF-8''..%2F..%2F..%2Fevil%3F.exe"));
        let core = core(&folder);
        let check = start(&core, server.link("a")).await;
        assert_eq!(check.name, "evil_.exe");
        finished(&core).await;
        assert_eq!(folder.names(), ["evil_.exe"]);
        core.shutdown().await;
    });
}

#[test]
fn nothing_is_ever_overwritten() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        fs::write(folder.path.join("a.bin"), "mine").unwrap();
        server.set(|s| s.slow = Duration::from_millis(40));
        let core = core(&folder);

        let check = start(&core, server.link("a.bin")).await;
        assert_eq!(check.name, "a.1.bin");
        assert_eq!(check.taken_name.as_deref(), Some("a.bin"));
        // A second download of it must not share the first one's name.
        assert_eq!(start(&core, server.link("a.bin")).await.name, "a.2.bin");
        // A file that appears while downloading is left alone too.
        fs::write(folder.path.join("a.1.bin"), "also mine").unwrap();

        wait(&core, "both finished", |d| {
            d.name == "a.3.bin" && matches!(d.state, DownloadState::Finished { .. })
        })
        .await;
        wait(&core, "the second", |d| {
            d.name == "a.2.bin" && matches!(d.state, DownloadState::Finished { .. })
        })
        .await;
        assert_eq!(folder.names(), ["a.1.bin", "a.2.bin", "a.3.bin", "a.bin"]);
        assert_eq!(
            fs::read_to_string(folder.path.join("a.bin")).unwrap(),
            "mine"
        );
        assert_eq!(
            fs::read_to_string(folder.path.join("a.1.bin")).unwrap(),
            "also mine"
        );
        core.shutdown().await;
    });
}

#[test]
fn a_file_that_changed_online_is_not_stitched_together() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;
        core.pause(id.clone()).await.unwrap();

        server.set(|s| {
            s.etag = "\"two\"";
            s.body = Arc::new(vec![7; 4 * MIB]);
            s.slow = Duration::ZERO;
        });
        core.resume(id.clone()).await.unwrap();
        assert_eq!(failed(&core).await.1, GrabError::FileChanged);

        core.resume(id).await.unwrap();
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.bin")).unwrap() == *server.body());
        core.shutdown().await;
    });
}

#[test]
fn a_part_without_its_control_file_is_downloaded_again() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;
        core.pause(id.clone()).await.unwrap();

        let control = folder
            .names()
            .into_iter()
            .find(|name| name.ends_with(".aria2"))
            .unwrap();
        fs::remove_file(folder.path.join(control)).unwrap();
        server.set(|s| s.slow = Duration::ZERO);
        core.resume(id).await.unwrap();
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.bin")).unwrap() == *server.body());
        core.shutdown().await;
    });
}

#[test]
fn cancel_deletes_the_part_and_an_empty_file_works() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;
        core.remove(id.clone()).await.unwrap();
        assert!(folder.names().is_empty(), "{:?}", folder.names());
        assert_eq!(core.remove(id).await, Err(GrabError::OutOfDate));

        server.set(|s| {
            s.body = Arc::new(Vec::new());
            s.slow = Duration::ZERO;
        });
        start(&core, server.link("empty")).await;
        finished(&core).await;
        assert_eq!(fs::metadata(folder.path.join("empty")).unwrap().len(), 0);
        core.shutdown().await;
    });
}

#[test]
fn a_folder_too_long_for_aria2_or_gone_cannot_be_written() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        let mut long = folder.path.clone();
        for _ in 0..5 {
            long.push("d".repeat(60));
        }
        fs::create_dir_all(&long).unwrap();
        assert!(long.as_os_str().len() > 300);
        core.set_save_folder(long).await.unwrap();
        start(&core, server.link("a.bin")).await;
        let (download, error) = failed(&core).await;
        assert_eq!(error, GrabError::CannotWrite);
        core.remove(download.id).await.unwrap();

        core.set_save_folder(folder.path.join("gone"))
            .await
            .unwrap();
        let check = core.check_link(server.link("a.bin")).await.unwrap();
        assert_eq!(core.add(check.check_id).await, Err(GrabError::CannotWrite));
        assert_eq!(
            core.add("no such check".to_string()).await,
            Err(GrabError::OutOfDate)
        );
        core.shutdown().await;
    });
}

async fn process_id(core: &Core) -> u32 {
    core.ask(Message::ProcessId).await.unwrap().unwrap()
}

fn is_running(id: u32) -> bool {
    let tasks = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {id}"), "/NH"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&tasks.stdout).contains("aria2c.exe")
}

#[test]
fn a_missing_or_stopped_aria2_is_reported_and_replaced() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        let missing = Core::new(folder.path.join("none.exe"), folder.path.clone()).unwrap();
        let check = missing.check_link(server.link("a.bin")).await.unwrap();
        assert_eq!(missing.add(check.check_id).await, Err(GrabError::Engine));

        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;
        let first = process_id(&core).await;
        std::process::Command::new("taskkill")
            .args(["/F", "/PID", &first.to_string()])
            .output()
            .unwrap();
        assert_eq!(failed(&core).await.1, GrabError::Engine);

        server.set(|s| s.slow = Duration::ZERO);
        core.resume(id).await.unwrap();
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.bin")).unwrap() == *server.body());
        let second = process_id(&core).await;
        assert!(second != first && is_running(second));
        core.shutdown().await;
        assert!(!is_running(second), "aria2 outlived the shutdown");
    });
}

#[test]
fn closing_warns_only_about_what_cannot_be_resumed() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("keep.bin")).await;
        part_way(&core).await;
        assert!(!core.close_blocked().await);

        server.set(|s| s.ranges = false);
        start(&core, server.link("lose.bin")).await;
        wait(&core, "started", |d| {
            d.name == "lose.bin" && d.received_bytes > 0
        })
        .await;
        let (send, receive) = mpsc::channel();
        core.watch(Box::new(move |update| {
            let _ = send.send(update);
        }))
        .await
        .unwrap();
        assert!(core.close_blocked().await);
        let warned = receive.try_iter().find_map(|update| match update {
            Update::CloseBlocked { downloads } => Some(downloads),
            _ => None,
        });
        let warned = warned.expect("no closeBlocked update");
        assert_eq!(warned.len(), 1);
        assert_eq!(warned[0].name, "lose.bin");

        let closing = Instant::now();
        core.shutdown().await;
        eprintln!("shutdown took {:?}", closing.elapsed());
        // The resumable part and its control file stay; the other is deleted.
        let left = folder.names();
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(
            left[0].ends_with(".part") && left[1].ends_with(".part.aria2"),
            "{left:?}"
        );
    });
}

#[test]
fn updates_have_the_shape_in_the_contract() {
    let download = Download {
        id: "1".into(),
        name: "a".into(),
        host: "h".into(),
        total_bytes: None,
        received_bytes: 2,
        can_resume: true,
        pieces: None,
        state: DownloadState::Finished { finished_at: 3 },
    };
    let json = serde_json::to_value(Update::List {
        downloads: vec![download],
    })
    .unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "type": "list", "downloads": [{
            "id": "1", "name": "a", "host": "h", "totalBytes": null,
            "receivedBytes": 2, "canResume": true, "pieces": null,
            "state": { "status": "finished", "finishedAt": 3 },
        }] })
    );
    let full = GrabError::DiskFull {
        drive: "C:".into(),
        needed_bytes: Some(4),
    };
    assert_eq!(
        serde_json::to_value(full).unwrap(),
        serde_json::json!({ "kind": "diskFull", "drive": "C:", "neededBytes": 4 })
    );
    assert_eq!(
        serde_json::to_value(Update::CloseBlocked { downloads: vec![] }).unwrap()["type"],
        "closeBlocked"
    );
}

fn part_of(folder: &Folder) -> Vec<u8> {
    let name = folder
        .names()
        .into_iter()
        .find(|name| name.ends_with(".part"))
        .unwrap();
    fs::read(folder.path.join(name)).unwrap()
}

/// Collects every update from here on.
async fn updates(core: &Core) -> mpsc::Receiver<Update> {
    let (send, receive) = mpsc::channel();
    core.watch(Box::new(move |update| {
        let _ = send.send(update);
    }))
    .await
    .unwrap();
    receive
}

fn listed(receive: &mpsc::Receiver<Update>, wanted: impl Fn(&DownloadState) -> bool) -> bool {
    receive.try_iter().any(|update| match update {
        Update::List { downloads } => downloads.iter().any(|d| wanted(&d.state)),
        _ => false,
    })
}

#[test]
fn a_sign_in_page_never_replaces_a_partial_file() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.zip")).await;
        let id = part_way(&core).await.id;
        core.pause(id.clone()).await.unwrap();
        let before = part_of(&folder);

        server.set(|s| {
            s.login = true;
            s.slow = Duration::ZERO;
        });
        core.resume(id.clone()).await.unwrap();
        let ended = wait(&core, "ended", |d| {
            matches!(
                d.state,
                DownloadState::Failed { .. } | DownloadState::Finished { .. }
            )
        })
        .await;
        assert_eq!(
            ended.state,
            DownloadState::Failed {
                error: GrabError::FileChanged
            }
        );
        assert!(part_of(&folder) == before, "the partial file was touched");

        // Signed in again: the next Retry starts from zero.
        server.set(|s| s.login = false);
        core.resume(id).await.unwrap();
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.zip")).unwrap() == *server.body());
        core.shutdown().await;
    });
}

#[test]
fn with_nothing_to_continue_a_changed_file_needs_one_retry() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        server.set(|s| {
            s.ranges = false;
            s.cut = Cut::Short;
        });
        let core = core(&folder);
        start(&core, server.link("a.iso")).await;
        let (download, _) = failed(&core).await;

        server.set(|s| {
            s.cut = Cut::None;
            s.etag = "\"two\"";
            s.body = Arc::new(vec![7; 2 * MIB]);
        });
        core.resume(download.id).await.unwrap();
        let ended = wait(&core, "ended", |d| {
            matches!(
                d.state,
                DownloadState::Failed { .. } | DownloadState::Finished { .. }
            )
        })
        .await;
        assert!(
            matches!(ended.state, DownloadState::Finished { .. }),
            "{:?}",
            ended.state
        );
        assert!(fs::read(folder.path.join("a.iso")).unwrap() == *server.body());
        core.shutdown().await;
    });
}

/// Denies, or allows again, making new files in a folder.
fn deny_new_files(folder: &Folder, deny: bool) {
    let user = std::env::var("USERNAME").unwrap();
    let (action, who) = match deny {
        true => ("/deny", format!("{user}:(WD)")),
        false => ("/remove:d", user),
    };
    let done = std::process::Command::new("icacls")
        .arg(&folder.path)
        .args([action, &who])
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

#[test]
fn retry_after_a_blocked_folder_keeps_the_downloaded_file() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;

        deny_new_files(&folder, true);
        let (_, error) = failed(&core).await;
        deny_new_files(&folder, false);
        assert_eq!(error, GrabError::CannotWrite);
        assert!(part_of(&folder) == *server.body(), "not all downloaded");

        server.asked.lock().unwrap().clear();
        core.resume(id).await.unwrap();
        finished(&core).await;
        assert!(fs::read(folder.path.join("a.bin")).unwrap() == *server.body());
        assert!(server.asked.lock().unwrap().is_empty(), "downloaded again");
        assert_eq!(folder.names(), ["a.bin"]);
        core.shutdown().await;
    });
}

#[test]
fn the_screens_hear_that_a_refusal_is_being_checked() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        let check = core.check_link(server.link("a")).await.unwrap();
        server.set(|s| s.status = 403);
        let receive = updates(&core).await;
        core.add(check.check_id).await.unwrap();

        let start = Instant::now();
        let mut queued = false;
        loop {
            assert!(start.elapsed() < Duration::from_secs(20), "never failed");
            let Ok(Update::List { downloads }) = receive.recv_timeout(Duration::from_secs(1))
            else {
                continue;
            };
            match downloads.first().map(|d| &d.state) {
                Some(DownloadState::Queued) => queued = true,
                Some(DownloadState::Failed { .. }) => break,
                _ => {}
            }
        }
        assert!(queued, "the row still looked as if it was running");
        core.shutdown().await;
    });
}

#[test]
fn a_failed_start_still_reports_what_aria2_took_with_it() {
    block_on(async {
        let (server, folder, programs) = (Server::new(4 * MIB), Folder::new(), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let program = programs.path.join("aria2c.exe");
        fs::copy(aria2(), &program).unwrap();
        let core = Core::new(program.clone(), folder.path.clone()).unwrap();
        start(&core, server.link("a.bin")).await;
        part_way(&core).await;
        let check = core.check_link(server.link("b.bin")).await.unwrap();

        let id = process_id(&core).await;
        let receive = updates(&core).await;
        std::process::Command::new("taskkill")
            .args(["/F", "/PID", &id.to_string()])
            .output()
            .unwrap();
        while is_running(id) || fs::remove_file(&program).is_err() {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(core.add(check.check_id).await, Err(GrabError::Engine));
        let engine = DownloadState::Failed {
            error: GrabError::Engine,
        };
        assert!(
            listed(&receive, |state| *state == engine),
            "no list was sent"
        );
        core.shutdown().await;
    });
}

/// Downloads all of `a.bin` into a folder that then refuses to take its name.
async fn downloaded_but_unnamed(core: &Core, server: &Server, folder: &Folder) -> String {
    server.set(|s| s.slow = Duration::from_millis(60));
    start(core, server.link("a.bin")).await;
    let id = part_way(core).await.id;
    deny_new_files(folder, true);
    let (_, error) = failed(core).await;
    deny_new_files(folder, false);
    assert_eq!(error, GrabError::CannotWrite);
    id
}

/// Leaves behind what an interrupted save of aria2's control file does.
fn leave_half_saved_control_file(folder: &Folder) {
    let part = folder
        .names()
        .into_iter()
        .find(|name| name.ends_with(".part"))
        .unwrap();
    fs::write(folder.path.join(format!("{part}.aria2__temp")), "half").unwrap();
}

#[test]
fn naming_a_file_removes_a_half_saved_control_file() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        let core = core(&folder);
        let id = downloaded_but_unnamed(&core, &server, &folder).await;
        leave_half_saved_control_file(&folder);
        core.resume(id).await.unwrap();
        finished(&core).await;
        assert_eq!(folder.names(), ["a.bin"]);
        core.shutdown().await;
    });
}

#[test]
fn cancel_removes_a_half_saved_control_file() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;
        // aria2 saves nothing while paused, so the file stays as written.
        core.pause(id.clone()).await.unwrap();
        leave_half_saved_control_file(&folder);
        core.remove(id).await.unwrap();
        assert!(folder.names().is_empty(), "{:?}", folder.names());
        core.shutdown().await;
    });
}

#[test]
fn closing_keeps_a_complete_file_that_has_no_name_yet() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        server.set(|s| s.ranges = false);
        let core = core(&folder);
        downloaded_but_unnamed(&core, &server, &folder).await;
        core.shutdown().await;
        assert!(
            folder.names().iter().any(|name| name.ends_with(".part")),
            "{:?}",
            folder.names()
        );
        assert!(part_of(&folder) == *server.body());
    });
}
