//! The download core against the real aria2 and a small server on this PC.
//! Run `npm run fetch:programs` first.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tauri::async_runtime::block_on;

use super::manager::Message;
use super::model::{Download, DownloadState, PauseReason, Update};
use super::store::{Record, Store};
use super::{Boxed, Choice, Core, Found, GrabError, Offer, Request, Shared, VideoHelper};
use super::{Cookie, News, Overall, SignIn};
use crate::shared::testing::Folder;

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
    /// The `Content-Type`, when there is one.
    kind: Option<&'static str>,
    /// Wait before answering, to act while a link is being checked.
    late: Duration,
    /// Pause after each 32 KiB, to leave time to act on a running download.
    slow: Duration,
    /// Keep back the end of the file, so that it cannot finish yet.
    hold_end: bool,
    /// Set once a request names the page it came from.
    referred: Arc<AtomicBool>,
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
            late: Duration::ZERO,
            kind: None,
            slow: Duration::ZERO,
            hold_end: false,
            referred: Arc::default(),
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
    if request.contains("\r\nreferer:") {
        now.referred.store(true, Ordering::SeqCst);
    }
    if now.cut != Cut::Reset {
        let _ = stream.read_exact(&mut byte);
    }
    thread::sleep(now.late);
    if request.starts_with("get /moved ") {
        let _ = stream.write_all(
            b"HTTP/1.1 302 Found\r\nLocation: /here\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    }
    if now.login {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n<html>please log in</html>");
        return;
    }
    if now.status != 200 {
        let kind = now.kind.map(|kind| format!("Content-Type: {kind}\r\n"));
        let head = format!(
            "HTTP/1.1 {} No\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
            now.status,
            kind.unwrap_or_default()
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
    if let Some(kind) = now.kind {
        head.push_str(&format!("Content-Type: {kind}\r\n"));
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
    let mut sent = first;
    for piece in part[..end].chunks(32 * 1024) {
        sent += piece.len();
        while sent == size && size > 1 && served.lock().unwrap().hold_end {
            thread::sleep(Duration::from_millis(10));
        }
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
    assert!(path.is_file(), "run `npm run fetch:programs` first");
    path
}

fn core(folder: &Folder) -> Core {
    with_videos(folder, Arc::new(FakeVideos::default()))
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
    let check = core.check_link(link, false).await.unwrap();
    core.add(check.check_id.clone(), None).await.unwrap();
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
            let found = core.check_link(link.to_string(), false).await;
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
            assert_eq!(
                core.check_link(server.link("a"), false).await.unwrap_err(),
                error
            );
        }
        let nowhere = core
            .check_link("http://127.0.0.1:1/a".to_string(), false)
            .await;
        assert_eq!(nowhere.unwrap_err(), GrabError::Network);

        // Refused after the check, so that aria2 is the one to hear it.
        for (status, error) in [
            (401, GrabError::AccessDenied),
            (403, GrabError::AccessDenied),
            (404, GrabError::NotFound),
        ] {
            server.set(|s| s.status = 200);
            let check = core.check_link(server.link("a"), false).await.unwrap();
            server.set(|s| s.status = status);
            core.add(check.check_id, None).await.unwrap();
            let (download, found) = failed(&core).await;
            assert_eq!(found, error, "for {status}");
            core.remove(download.id).await.unwrap();
        }
        assert!(folder.names().is_empty());
        core.shutdown().await;
    });
}

#[test]
fn a_redirect_does_not_tell_the_next_site_the_link() {
    block_on(async {
        let server = Server::new(1000);
        let client = super::link::client().unwrap();
        let found = super::link::check_new(&client, &server.link("moved")).await;
        assert!(found.is_ok());
        // Both requests reached the server: the link, and where it led.
        assert_eq!(server.asked.lock().unwrap().len(), 2);
        let served = server.served.lock().unwrap();
        assert!(!served.referred.load(Ordering::SeqCst));
    });
}

#[test]
fn a_download_reports_its_progress_and_its_end() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(40));
        let core = core(&folder);
        let (tell, heard) = mpsc::channel();
        let hear = move |news| {
            let _ = tell.send(news);
        };
        core.report_to(Box::new(hear)).await.unwrap();

        start(&core, server.link("a.bin")).await;
        finished(&core).await;
        // The loop says it after the turn that finished the file.
        core.save_folder().await.unwrap();

        let news: Vec<News> = heard.try_iter().collect();
        let ended = News::Ended {
            name: "a.bin".into(),
            failed: false,
        };
        assert_eq!(news.iter().filter(|news| **news == ended).count(), 1);
        assert!(
            news.iter()
                .any(|news| matches!(news, News::Overall(Overall::Percent(1..100))))
        );
        assert_eq!(news.last(), Some(&News::Overall(Overall::Idle)));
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
        assert_eq!(check.name, "a (1).bin");
        assert_eq!(check.taken_name.as_deref(), Some("a.bin"));
        // A second download of it must not share the first one's name.
        assert_eq!(start(&core, server.link("a.bin")).await.name, "a (2).bin");
        // A file that appears while downloading is left alone too.
        fs::write(folder.path.join("a (1).bin"), "also mine").unwrap();

        wait(&core, "both finished", |d| {
            d.name == "a (3).bin" && matches!(d.state, DownloadState::Finished { .. })
        })
        .await;
        wait(&core, "the second", |d| {
            d.name == "a (2).bin" && matches!(d.state, DownloadState::Finished { .. })
        })
        .await;
        assert_eq!(
            folder.names(),
            ["a (1).bin", "a (2).bin", "a (3).bin", "a.bin"]
        );
        assert_eq!(
            fs::read_to_string(folder.path.join("a.bin")).unwrap(),
            "mine"
        );
        assert_eq!(
            fs::read_to_string(folder.path.join("a (1).bin")).unwrap(),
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
        let check = core.check_link(server.link("a.bin"), false).await.unwrap();
        assert_eq!(
            core.add(check.check_id, None).await,
            Err(GrabError::CannotWrite)
        );
        assert_eq!(
            core.add("no such check".to_string(), None).await,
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
        let spare = Folder::new();
        let missing = Core::new(
            folder.path.join("none.exe"),
            folder.path.clone(),
            &spare.database(),
            Arc::new(FakeVideos::default()),
        )
        .unwrap();
        let check = missing
            .check_link(server.link("a.bin"), false)
            .await
            .unwrap();
        assert_eq!(
            missing.add(check.check_id, None).await,
            Err(GrabError::Engine)
        );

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
        video: None,
        can_open: false,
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
            "video": null, "canOpen": false,
            "state": { "status": "finished", "finishedAt": 3 },
        }] })
    );
    // The shapes under "Videos" in the contract.
    let json = |value| serde_json::to_value(value).unwrap();
    assert_eq!(
        serde_json::to_value(page()).unwrap()["choices"][1],
        serde_json::json!({ "choice": "sound", "height": null, "totalBytes": null })
    );
    assert!(serde_json::to_value(page()).unwrap()["inPlaylist"] == false);
    assert_eq!(
        serde_json::to_value(DownloadState::Joining).unwrap(),
        serde_json::json!({ "status": "joining" })
    );
    assert_eq!(
        json(GrabError::RobotCheck),
        serde_json::json!({ "kind": "robotCheck" })
    );
    assert_eq!(
        json(GrabError::VideoHelper),
        serde_json::json!({ "kind": "videoHelper" })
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
        let core = core(&folder);
        let id = downloaded_but_unnamed(&core, &server, &folder).await;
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
        let check = core.check_link(server.link("a"), false).await.unwrap();
        server.set(|s| s.status = 403);
        let receive = updates(&core).await;
        core.add(check.check_id, None).await.unwrap();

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
        let core = Core::new(
            program.clone(),
            folder.path.clone(),
            &folder.database(),
            Arc::new(FakeVideos::default()),
        )
        .unwrap();
        start(&core, server.link("a.bin")).await;
        part_way(&core).await;
        let check = core.check_link(server.link("b.bin"), false).await.unwrap();

        let id = process_id(&core).await;
        let receive = updates(&core).await;
        std::process::Command::new("taskkill")
            .args(["/F", "/PID", &id.to_string()])
            .output()
            .unwrap();
        while is_running(id) || fs::remove_file(&program).is_err() {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(core.add(check.check_id, None).await, Err(GrabError::Engine));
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
    // The file must not be complete before the folder refuses it (BUG-0012).
    server.set(|s| s.hold_end = true);
    start(core, server.link("a.bin")).await;
    let id = part_way(core).await.id;
    deny_new_files(folder, true);
    server.set(|s| s.hold_end = false);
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

const APP_CLOSED: DownloadState = DownloadState::Paused {
    reason: PauseReason::AppClosed,
};

fn saved(folder: &Folder) -> Vec<Record> {
    Store::open(&folder.database()).unwrap().load().unwrap()
}

fn running(download: &Download) -> bool {
    matches!(download.state, DownloadState::Running { .. })
}

/// `"r"` running, `"q"` queued, `"p"` paused, `"f"` failed, `"d"` done.
fn letters(downloads: &[Download]) -> String {
    downloads
        .iter()
        .map(|download| match download.state {
            DownloadState::Running { .. } => 'r',
            DownloadState::Queued => 'q',
            DownloadState::Paused { .. } => 'p',
            DownloadState::Failed { .. } => 'f',
            DownloadState::Finished { .. } => 'd',
            DownloadState::Joining => 'j',
        })
        .collect()
}

async fn until_list(core: &Core, wanted: &str) -> Vec<Download> {
    let start = Instant::now();
    loop {
        let downloads = list(core).await;
        if letters(&downloads) == wanted {
            return downloads;
        }
        assert!(
            start.elapsed() < Duration::from_secs(40),
            "wanted {wanted}, have {}",
            letters(&downloads)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Five downloads, too slow to finish by themselves.
async fn five(core: &Core, server: &Server) {
    server.set(|s| s.slow = Duration::from_millis(200));
    for number in 1..=5 {
        start(core, server.link(&format!("{number}.bin"))).await;
    }
}

async fn all_finished(core: &Core, server: &Server, folder: &Folder, count: usize) {
    until_list(core, &"d".repeat(count)).await;
    for download in list(core).await {
        assert!(fs::read(folder.path.join(&download.name)).unwrap() == *server.body());
    }
}

#[test]
fn three_run_at_once_and_stopping_one_starts_the_next() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        let core = core(&folder);
        five(&core, &server).await;
        let ids: Vec<String> = until_list(&core, "rrrqq")
            .await
            .into_iter()
            .map(|d| d.id)
            .collect();

        core.pause(ids[0].clone()).await.unwrap();
        until_list(&core, "prrrq").await;
        core.remove(ids[1].clone()).await.unwrap();
        until_list(&core, "prrr").await;
        // No free slot, so it waits, ahead of nothing and behind nobody.
        core.resume(ids[0].clone()).await.unwrap();
        until_list(&core, "qrrr").await;

        server.set(|s| s.slow = Duration::ZERO);
        all_finished(&core, &server, &folder, 4).await;
        core.shutdown().await;
    });
}

#[test]
fn a_cleared_queue_can_be_brought_back_for_eight_seconds() {
    block_on(async {
        let (server, folder) = (Server::new(8 * MIB), Folder::new());
        let core = core(&folder);
        five(&core, &server).await;
        let first = part_way(&core).await.id;
        // Pause it, and resume it with no slot free: queued, with a part.
        core.pause(first.clone()).await.unwrap();
        until_list(&core, "prrrq").await;
        core.resume(first).await.unwrap();
        let before = until_list(&core, "qrrrq").await;
        let part = folder.path.join(&saved(&folder)[0].temporary);

        assert_eq!(core.clear_queue().await.unwrap().removed, 2);
        assert_eq!(letters(&list(&core).await), "rrr");
        assert_eq!(saved(&folder).len(), 5, "the records are kept for Undo");
        assert!(part.is_file());
        core.undo_clear_queue().await.unwrap();
        let after = until_list(&core, "qrrrq").await;
        let ids = |list: &[Download]| list.iter().map(|d| d.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&after), ids(&before), "back in their places");

        core.clear_queue().await.unwrap();
        tokio::time::sleep(Duration::from_millis(9000)).await;
        assert_eq!(core.undo_clear_queue().await, Err(GrabError::OutOfDate));
        assert_eq!(saved(&folder).len(), 3);
        assert!(!part.exists(), "the cleared part is still there");
        core.shutdown().await;
    });
}

#[test]
fn clearing_again_or_closing_makes_a_clear_final() {
    block_on(async {
        let (server, folder) = (Server::new(8 * MIB), Folder::new());
        let core = core(&folder);
        five(&core, &server).await;
        core.clear_queue().await.unwrap();
        assert_eq!(core.clear_queue().await.unwrap().removed, 0);
        assert_eq!(saved(&folder).len(), 3);
        assert_eq!(core.undo_clear_queue().await, Err(GrabError::OutOfDate));

        start(&core, server.link("6.bin")).await;
        assert_eq!(core.clear_queue().await.unwrap().removed, 1);
        core.shutdown().await;
        assert_eq!(saved(&folder).len(), 3);
    });
}

#[test]
fn a_finished_link_is_erased_and_clearing_finished_keeps_the_files() {
    block_on(async {
        let (server, folder) = (Server::new(MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(20));
        let core = core(&folder);
        let secret = "k3y-that-must-not-stay";
        start(&core, server.link(&format!("a.bin?token={secret}"))).await;
        let holds_it = || {
            let database = fs::read(folder.database()).unwrap();
            database
                .windows(secret.len())
                .any(|bytes| bytes == secret.as_bytes())
        };
        assert!(holds_it(), "resume needs the link");

        finished(&core).await;
        assert_eq!(saved(&folder)[0].link, "");
        assert!(!holds_it(), "the erased link is still in the database file");

        core.clear_finished().await.unwrap();
        assert!(list(&core).await.is_empty() && saved(&folder).is_empty());
        assert_eq!(folder.names(), ["a.bin"]);
        core.shutdown().await;
    });
}

#[test]
fn closing_and_opening_again_offers_the_downloads_again() {
    block_on(async {
        let (server, folder, other) = (Server::new(4 * MIB), Folder::new(), Folder::new());
        let first = core(&folder);
        first.set_save_folder(other.path.clone()).await.unwrap();
        five(&first, &server).await;
        part_way(&first).await;
        let id = list(&first).await[1].id.clone();
        first.pause(id).await.unwrap();
        until_list(&first, "rprrq").await;
        first.shutdown().await;

        // A file that looks like a part, but that Grab has no record of.
        fs::write(other.path.join(".grab-0000000000000000.part"), "someone's").unwrap();
        let second = core(&folder);
        assert_eq!(second.save_folder().await.unwrap(), other.path);
        let restored = list(&second).await;
        assert!(
            restored.iter().all(|d| d.state == APP_CLOSED),
            "{restored:?}"
        );
        assert!(restored[0].received_bytes > 0);

        server.set(|s| s.slow = Duration::ZERO);
        for download in &restored {
            second.resume(download.id.clone()).await.unwrap();
        }
        all_finished(&second, &server, &other, 5).await;
        assert_eq!(other.names().len(), 6, "{:?}", other.names());
        second.shutdown().await;
    });
}

#[test]
fn what_cannot_resume_starts_again_and_a_failure_stays_a_failure() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        let first = core(&folder);
        let check = first
            .check_link(server.link("gone.bin"), false)
            .await
            .unwrap();
        server.set(|s| s.status = 404);
        first.add(check.check_id, None).await.unwrap();
        failed(&first).await;

        server.set(|s| {
            s.status = 200;
            s.ranges = false;
            s.slow = Duration::from_millis(100);
        });
        start(&first, server.link("once.bin")).await;
        wait(&first, "started", |d| running(d) && d.received_bytes > 0).await;
        // The process "dies" here: nothing is tidied up.
        first.crash().await;

        let second = core(&folder);
        let restored = list(&second).await;
        assert_eq!(
            restored[0].state,
            DownloadState::Failed {
                error: GrabError::NotFound
            }
        );
        assert_eq!(restored[1].state, APP_CLOSED);
        assert_eq!(restored[1].received_bytes, 0);
        assert!(folder.names().is_empty(), "{:?}", folder.names());
        second.shutdown().await;
    });
}

#[test]
fn a_file_changed_while_grab_was_closed_is_not_joined_to_the_old_part() {
    block_on(async {
        let (server, folder) = (Server::new(4 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let first = core(&folder);
        start(&first, server.link("a.bin")).await;
        let id = part_way(&first).await.id;
        first.shutdown().await;

        server.set(|s| {
            s.etag = "\"two\"";
            s.body = Arc::new(vec![7; 4 * MIB]);
            s.slow = Duration::ZERO;
        });
        let second = core(&folder);
        second.resume(id.clone()).await.unwrap();
        assert_eq!(failed(&second).await.1, GrabError::FileChanged);
        second.shutdown().await;

        // The next Retry starts from zero, in yet another run.
        let third = core(&folder);
        third.resume(id).await.unwrap();
        all_finished(&third, &server, &folder, 1).await;
        third.shutdown().await;
    });
}

#[test]
fn a_part_on_a_missing_drive_is_left_for_when_it_returns() {
    block_on(async {
        let (server, folder, drive) = (Server::new(4 * MIB), Folder::new(), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let core = core(&folder);
        core.set_save_folder(drive.path.clone()).await.unwrap();
        start(&core, server.link("a.bin")).await;
        let id = part_way(&core).await.id;
        core.pause(id.clone()).await.unwrap();
        // aria2 lets go of the file a moment after pausing.
        let unplugged = drive.path.with_extension("unplugged");
        while fs::rename(&drive.path, &unplugged).is_err() {
            thread::sleep(Duration::from_millis(20));
        }

        core.resume(id.clone()).await.unwrap();
        assert_eq!(failed(&core).await.1, GrabError::CannotWrite);
        assert!(!drive.path.exists(), "the folder was made again");

        fs::rename(&unplugged, &drive.path).unwrap();
        server.set(|s| s.slow = Duration::ZERO);
        server.asked.lock().unwrap().clear();
        core.resume(id).await.unwrap();
        all_finished(&core, &server, &drive, 1).await;
        let asked = server.asked.lock().unwrap().clone();
        assert!(
            !asked.iter().any(String::is_empty),
            "downloaded from the start: {asked:?}"
        );
        core.shutdown().await;
    });
}

#[test]
fn a_whole_unnamed_file_is_named_after_a_restart_without_downloading() {
    block_on(async {
        let (server, folder) = (Server::new(2 * MIB), Folder::new());
        let first = core(&folder);
        let id = downloaded_but_unnamed(&first, &server, &folder).await;
        first.shutdown().await;

        server.asked.lock().unwrap().clear();
        let second = core(&folder);
        second.resume(id).await.unwrap();
        all_finished(&second, &server, &folder, 1).await;
        assert!(server.asked.lock().unwrap().is_empty());
        second.shutdown().await;
    });
}

#[test]
fn a_database_that_cannot_be_opened_is_left_alone() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        // Not a database, and one written by a newer Grab.
        let newer = {
            let spare = Folder::new();
            let connection = rusqlite::Connection::open(spare.database()).unwrap();
            connection.pragma_update(None, "user_version", 2).unwrap();
            drop(connection);
            fs::read(spare.database()).unwrap()
        };
        for contents in [b"not a database, but someone's data".repeat(200), newer] {
            fs::write(folder.database(), &contents).unwrap();
            let core = core(&folder);
            let found = core.watch(Box::new(|_| {})).await;
            assert_eq!(found, Err(GrabError::Unknown));
            let check = core.check_link(server.link("a"), false).await;
            assert_eq!(check.unwrap_err(), GrabError::Unknown);
            assert!(!core.close_blocked().await);
            core.shutdown().await;
            assert!(fs::read(folder.database()).unwrap() == contents);
        }
    });
}

/// Run by the test below in a process of its own, which is then killed.
#[test]
#[ignore = "only the crash test runs this"]
fn downloads_until_killed() {
    let Ok(link) = std::env::var("GRAB_CRASH_LINK") else {
        return;
    };
    let path = |name: &str| PathBuf::from(std::env::var(name).unwrap());
    block_on(async {
        let database = path("GRAB_CRASH_DATABASE");
        let core = Core::new(
            aria2(),
            path("GRAB_CRASH_FOLDER"),
            &database,
            Arc::new(FakeVideos::default()),
        )
        .unwrap();
        for number in 1..=5 {
            start(&core, format!("{link}/{number}.bin")).await;
        }
        let id = process_id(&core).await;
        fs::write(database.with_extension("aria2"), id.to_string()).unwrap();
        tokio::time::sleep(Duration::from_secs(120)).await;
    });
}

#[test]
fn killing_the_process_part_way_loses_nothing() {
    let (server, folder) = (Server::new(4 * MIB), Folder::new());
    server.set(|s| s.slow = Duration::from_millis(250));
    let note = folder.database().with_extension("aria2");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "downloads::tests::downloads_until_killed",
            "--exact",
            "--ignored",
        ])
        .env("GRAB_CRASH_LINK", &server.address)
        .env("GRAB_CRASH_FOLDER", &folder.path)
        .env("GRAB_CRASH_DATABASE", folder.database())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    // Wait for the regular save of the bytes received, then kill it.
    let start = Instant::now();
    loop {
        let ended = child.try_wait().unwrap().is_some();
        // The child writes the note once all five are on the list. Before that
        // the database is the child's alone to set up: opening it here too, both
        // could create the tables, and the child's open then fails (BUG-0013).
        if note.is_file() && saved(&folder).first().is_some_and(|r| r.received > 0) {
            break;
        }
        if ended || start.elapsed() >= Duration::from_secs(40) {
            let _ = child.kill();
            // What the child's test printed, such as why it failed.
            let output = child.wait_with_output().unwrap();
            panic!(
                "nothing was saved (child ended by itself: {ended})\n{}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
        thread::sleep(Duration::from_millis(200));
    }
    let engine: u32 = fs::read_to_string(&note).unwrap().parse().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_file(&note).unwrap();
    while is_running(engine) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "aria2 outlived Grab"
        );
        thread::sleep(Duration::from_millis(200));
    }

    block_on(async {
        server.set(|s| s.slow = Duration::ZERO);
        server.asked.lock().unwrap().clear();
        let core = core(&folder);
        let restored = list(&core).await;
        assert_eq!(restored.len(), 5);
        assert!(
            restored.iter().all(|d| d.state == APP_CLOSED),
            "{restored:?}"
        );
        assert!(restored[0].received_bytes > 0);
        for download in &restored {
            core.resume(download.id.clone()).await.unwrap();
        }
        all_finished(&core, &server, &folder, 5).await;
        assert_eq!(
            folder.names(),
            ["1.bin", "2.bin", "3.bin", "4.bin", "5.bin"]
        );
        core.shutdown().await;
    });
}

#[test]
fn the_pieces_are_read_back_from_aria2s_control_file() {
    block_on(async {
        // Large, so that the eight connections do not all finish their first
        // piece at the moment the file is done.
        let (server, folder) = (Server::new(32 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(60));
        let first = core(&folder);
        start(&first, server.link("a.bin")).await;
        let id = wait(&first, "some parts", |d| {
            d.pieces.as_ref().is_some_and(|parts| parts.contains(&true))
        })
        .await
        .id;
        first.pause(id).await.unwrap();
        let reported = list(&first).await.remove(0).pieces;
        first.shutdown().await;
        let control = folder
            .names()
            .into_iter()
            .find(|name| name.ends_with(".aria2"))
            .unwrap();
        let control = folder.path.join(control);
        let written = fs::read(&control).unwrap();

        let shown = async || {
            let core = core(&folder);
            let download = list(&core).await.remove(0);
            core.shutdown().await;
            assert_eq!(download.state, APP_CLOSED);
            download.pieces
        };
        let parts = reported.clone().unwrap();
        assert!(parts.contains(&true) && parts.contains(&false), "{parts:?}");
        assert_eq!(shown().await, reported, "aria2's own report");

        fs::write(&control, &written[..written.len().min(20)]).unwrap();
        assert_eq!(shown().await, None, "cut off");
        let mut damaged = written.clone();
        damaged[1] = 9;
        fs::write(&control, damaged).unwrap();
        assert_eq!(shown().await, None, "another version");
        fs::remove_file(&control).unwrap();
        assert_eq!(shown().await, None, "missing");
    });
}

#[test]
fn undo_while_a_link_is_being_checked_does_not_strand_the_download() {
    block_on(async {
        let (server, folder) = (Server::new(MIB), Folder::new());
        let core = core(&folder);
        let check = core.check_link(server.link("a.bin"), false).await.unwrap();
        server.set(|s| s.status = 500);
        core.add(check.check_id, None).await.unwrap();
        let (download, _) = failed(&core).await;

        server.set(|s| {
            s.status = 200;
            s.late = Duration::from_secs(1);
        });
        core.resume(download.id).await.unwrap();
        assert_eq!(core.clear_queue().await.unwrap().removed, 1);
        // The answer arrives while the download is cleared.
        tokio::time::sleep(Duration::from_secs(2)).await;
        server.set(|s| s.late = Duration::ZERO);
        core.undo_clear_queue().await.unwrap();
        all_finished(&core, &server, &folder, 1).await;
        core.shutdown().await;
    });
}

/// SQLite's file change counter, which goes up once for each write.
/// https://www.sqlite.org/fileformat2.html#file_change_counter
fn writes(folder: &Folder) -> u32 {
    let database = fs::read(folder.database()).unwrap();
    u32::from_be_bytes(database[24..28].try_into().unwrap())
}

#[test]
fn running_downloads_are_not_written_on_every_tick() {
    block_on(async {
        let (server, folder) = (Server::new(16 * MIB), Folder::new());
        server.set(|s| s.slow = Duration::from_millis(500));
        let core = core(&folder);
        for number in 1..=3 {
            start(&core, server.link(&format!("{number}.bin"))).await;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = writes(&folder);
        tokio::time::sleep(Duration::from_secs(10)).await;
        let count = writes(&folder) - before;
        assert_eq!(letters(&list(&core).await), "rrr");
        // Two or three of the saves made every five seconds, three rows each.
        assert!((3..=9).contains(&count), "{count} writes in 10 s");
        core.shutdown().await;
    });
}

#[test]
fn undo_never_leaves_more_than_three_running() {
    block_on(async {
        let (server, folder) = (Server::new(16 * MIB), Folder::new());
        let core = core(&folder);
        let check = core.check_link(server.link("3.bin"), false).await.unwrap();
        server.set(|s| s.status = 500);
        core.add(check.check_id, None).await.unwrap();
        let third = failed(&core).await.0.id;

        server.set(|s| {
            s.status = 200;
            s.slow = Duration::from_millis(250);
        });
        start(&core, server.link("1.bin")).await;
        start(&core, server.link("2.bin")).await;
        let fourth = core.check_link(server.link("4.bin"), false).await.unwrap();

        server.set(|s| s.late = Duration::from_secs(3));
        core.resume(third).await.unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(core.clear_queue().await.unwrap().removed, 1);
        server.set(|s| s.late = Duration::ZERO);
        core.add(fourth.check_id, None).await.unwrap();
        core.undo_clear_queue().await.unwrap();

        let answered = Instant::now();
        while answered.elapsed() < Duration::from_secs(4) {
            let now = letters(&list(&core).await);
            assert_eq!(now, "qrrr", "the one brought back must wait");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        all_finished(&core, &server, &folder, 4).await;
        core.shutdown().await;
    });
}

#[test]
fn a_web_page_is_not_taken_for_a_file() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        for (kind, ranges) in [
            ("text/html", true),
            ("text/html", false),
            ("Text/HTML; Charset=UTF-8", false),
            ("application/xhtml+xml ;charset=utf-8", true),
        ] {
            server.set(|s| {
                s.kind = Some(kind);
                s.ranges = ranges;
            });
            for path in ["watch", "moved"] {
                let found = core.check_link(server.link(path), false).await;
                // The fake helper finds no video on any page.
                assert_eq!(found.unwrap_err(), GrabError::NoVideo, "{kind} {path}");
            }
        }
        // `inline` is how a browser shows a page, even if the name says otherwise.
        server.set(|s| s.disposition = Some("inline; filename=\"attachment.html\""));
        let found = core.check_link(server.link("a"), false).await;
        assert_eq!(found.unwrap_err(), GrabError::NoVideo);

        // A page sent to be saved is a file.
        for sent in ["attachment", "Attachment; filename=\"a.html\""] {
            server.set(|s| s.disposition = Some(sent));
            core.check_link(server.link("a"), false).await.unwrap();
        }
        server.set(|s| s.disposition = None);
        for kind in [Some("application/zip"), Some("text/plain"), None] {
            server.set(|s| s.kind = kind);
            core.check_link(server.link("a"), false).await.unwrap();
        }
        core.shutdown().await;
    });
}

/// A video helper with no programs behind it. Only links with `video` in them
/// have a video.
#[derive(Default)]
struct FakeVideos {
    lookups: AtomicUsize,
    downloads: AtomicUsize,
    remembered: Mutex<Option<(String, Found)>>,
    /// What the next download does instead of finishing.
    fails: Mutex<Option<GrabError>>,
    /// Waits here, with half of the video written.
    hold: AtomicBool,
    join: AtomicBool,
    /// The estimate of the size changes all the time, as yt-dlp's can.
    wobble: AtomicBool,
    /// The sign-in of each lookup and each download.
    signed: Mutex<Vec<Option<SignIn>>>,
}

const VIDEO_BYTES: usize = 6000;

fn page() -> Found {
    let offer = |choice, height, total_bytes| Offer {
        choice,
        height,
        total_bytes,
    };
    Found {
        // Characters a file name cannot have, and far too long.
        title: format!("AC/DC: \u{202e}live? {}", "la ".repeat(300)),
        seconds: Some(61),
        in_playlist: false,
        choices: vec![
            offer(Choice::Best, Some(720), Some(VIDEO_BYTES as u64)),
            offer(Choice::Sound, None, None),
        ],
    }
}

impl VideoHelper for FakeVideos {
    fn remembered(&self, link: &str, _: Option<&SignIn>) -> Option<Found> {
        let remembered = self.remembered.lock().unwrap();
        let same = remembered.as_ref().filter(|(known, _)| known == link);
        same.map(|(_, found)| found.clone())
    }

    fn look_up(
        self: Arc<Self>,
        link: String,
        sign_in: Option<SignIn>,
    ) -> Boxed<Result<Found, GrabError>> {
        Box::pin(async move {
            self.signed.lock().unwrap().push(sign_in);
            self.lookups.fetch_add(1, Ordering::SeqCst);
            if link.contains("slow-page") {
                tokio::time::sleep(Duration::from_secs(30)).await;
            }
            if !link.contains("video") {
                return Err(GrabError::NoVideo);
            }
            *self.remembered.lock().unwrap() = Some((link, page()));
            Ok(page())
        })
    }

    fn download(
        self: Arc<Self>,
        request: Request,
        progress: Shared,
    ) -> Boxed<Result<(), GrabError>> {
        Box::pin(async move {
            self.signed.lock().unwrap().push(request.sign_in.clone());
            self.downloads.fetch_add(1, Ordering::SeqCst);
            if let Some(error) = self.fails.lock().unwrap().take() {
                return Err(error);
            }
            let part = request.folder.join("half");
            let resumed = fs::read(&part).unwrap_or_default();
            fs::write(&part, vec![7; VIDEO_BYTES / 2]).unwrap();
            progress.lock().received = (VIDEO_BYTES / 2) as u64;
            while self.hold.load(Ordering::SeqCst) {
                progress.lock().joining = self.join.load(Ordering::SeqCst);
                if self.wobble.load(Ordering::SeqCst) {
                    let mut progress = progress.lock();
                    progress.total = Some(progress.total.unwrap_or(VIDEO_BYTES as u64) + 1);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            // The last byte says whether this carried on from an earlier run.
            let mut whole = vec![7; VIDEO_BYTES];
            whole[VIDEO_BYTES - 1] = u8::from(!resumed.is_empty());
            let file = request.folder.join(request.choice.file_name());
            fs::write(file, whole).unwrap();
            progress.lock().received = VIDEO_BYTES as u64;
            Ok(())
        })
    }
}

fn with_videos(folder: &Folder, videos: Arc<FakeVideos>) -> Core {
    Core::new(aria2(), folder.path.clone(), &folder.database(), videos).unwrap()
}

async fn start_video(core: &Core, link: &str, choice: Choice) -> String {
    let check = core.check_link(link.to_string(), false).await.unwrap();
    core.add(check.check_id, Some(choice)).await.unwrap();
    list(core).await.pop().unwrap().id
}

/// Waits until the first download is as `wanted` says.
async fn until(core: &Core, wanted: impl Fn(&Download) -> bool) -> Download {
    let began = Instant::now();
    loop {
        let first = list(core).await.remove(0);
        if wanted(&first) {
            return first;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "{first:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn is_finished(download: &Download) -> bool {
    matches!(download.state, DownloadState::Finished { .. })
}

#[test]
fn a_video_page_is_offered_and_saved_under_a_safe_short_name() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let videos = Arc::new(FakeVideos::default());
        let core = with_videos(&folder, videos.clone());
        let link = server.link("video");
        let check = core.check_link(link.clone(), false).await.unwrap();
        assert!(check.can_resume);
        assert_eq!(check.total_bytes, Some(VIDEO_BYTES as u64));
        assert!(
            check.name.starts_with("AC_DC_ live_ la la"),
            "{}",
            check.name
        );
        assert!(check.name.ends_with(".mp4") && check.name.len() <= 110);
        assert_eq!(check.video.unwrap().choices.len(), 2);

        // A choice the page did not offer, or none, adds nothing.
        for choice in [None, Some(Choice::Small)] {
            let refused = core.add(check.check_id.clone(), choice).await;
            assert_eq!(refused, Err(GrabError::OutOfDate));
        }
        core.add(check.check_id, Some(Choice::Best)).await.unwrap();
        let done = until(&core, is_finished).await;
        assert_eq!(done.received_bytes, VIDEO_BYTES as u64);
        assert_eq!(done.video.unwrap().height, Some(720));
        // Only the file: the download's own folder is gone.
        assert_eq!(folder.names(), std::slice::from_ref(&done.name));
        let file = folder.path.join(&done.name);
        let mark = fs::read_to_string(format!("{}:Zone.Identifier", file.display()));
        assert!(mark.unwrap().contains("ZoneId=3"));

        let sound = start_video(&core, &link, Choice::Sound).await;
        until(&core, |_| true).await;
        let began = Instant::now();
        while !list(&core)
            .await
            .iter()
            .any(|d| d.id == sound && is_finished(d))
        {
            assert!(began.elapsed() < Duration::from_secs(20));
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(list(&core).await[1].name.ends_with(".m4a"));
        core.shutdown().await;
    });
}

#[test]
fn changing_the_folder_does_not_look_the_video_up_again() {
    block_on(async {
        let (server, folder, other) = (Server::new(1000), Folder::new(), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let videos = Arc::new(FakeVideos::default());
        let core = with_videos(&folder, videos.clone());
        core.check_link(server.link("video"), false).await.unwrap();

        let asked = server.asked.lock().unwrap().len();
        core.set_save_folder(other.path.clone()).await.unwrap();
        core.check_link(server.link("video"), false).await.unwrap();
        assert_eq!(videos.lookups.load(Ordering::SeqCst), 1);
        assert_eq!(
            server.asked.lock().unwrap().len(),
            asked,
            "the site was asked again"
        );

        // A failed lookup is not remembered.
        for _ in 0..2 {
            let none = core.check_link(server.link("page"), false).await;
            assert_eq!(none.unwrap_err(), GrabError::NoVideo);
        }
        assert_eq!(videos.lookups.load(Ordering::SeqCst), 3);
        core.shutdown().await;
    });
}

#[test]
fn a_new_check_stops_the_one_before() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let core = with_videos(&folder, Arc::new(FakeVideos::default()));
        let first = core.clone();
        let link = server.link("video/slow-page");
        let slow = tauri::async_runtime::spawn(async move { first.check_link(link, false).await });
        tokio::time::sleep(Duration::from_millis(500)).await;
        core.check_link(server.link("video"), false).await.unwrap();
        assert_eq!(slow.await.unwrap().unwrap_err(), GrabError::OutOfDate);
        core.shutdown().await;
    });
}

#[test]
fn a_video_can_be_paused_cancelled_and_offered_again_after_a_restart() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let videos = Arc::new(FakeVideos::default());
        videos.hold.store(true, Ordering::SeqCst);
        let core = with_videos(&folder, videos.clone());
        let id = start_video(&core, &server.link("video"), Choice::Best).await;
        let running = until(&core, |d| d.received_bytes > 0).await;
        let filled = running.pieces.unwrap().iter().filter(|p| **p).count();
        assert_eq!(filled, 30);

        core.pause(id.clone()).await.unwrap();
        let paused = until(&core, |_| true).await;
        assert_eq!(
            paused.state,
            DownloadState::Paused {
                reason: PauseReason::User
            }
        );
        assert_eq!(folder.names().len(), 1, "the part folder is kept");

        core.resume(id.clone()).await.unwrap();
        until(&core, |d| matches!(d.state, DownloadState::Running { .. })).await;
        core.shutdown().await;

        let core = with_videos(&folder, videos.clone());
        let back = until(&core, |_| true).await;
        assert_eq!(
            back.state,
            DownloadState::Paused {
                reason: PauseReason::AppClosed
            }
        );
        assert_eq!((back.received_bytes, back.video), (3000, running.video));

        // Both parts are in: it can be cancelled, and not paused.
        videos.join.store(true, Ordering::SeqCst);
        core.resume(id.clone()).await.unwrap();
        until(&core, |d| d.state == DownloadState::Joining).await;
        assert_eq!(core.pause(id.clone()).await, Err(GrabError::OutOfDate));
        core.remove(id).await.unwrap();
        assert_eq!(folder.names(), Vec::<String>::new());
        core.shutdown().await;
    });
}

#[test]
fn a_video_carries_on_from_its_folder_and_says_why_it_failed() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let videos = Arc::new(FakeVideos::default());
        videos.hold.store(true, Ordering::SeqCst);
        let core = with_videos(&folder, videos.clone());
        let id = start_video(&core, &server.link("video"), Choice::Best).await;
        until(&core, |d| d.received_bytes > 0).await;
        core.pause(id.clone()).await.unwrap();

        *videos.fails.lock().unwrap() = Some(GrabError::DiskFull {
            drive: String::new(),
            needed_bytes: None,
        });
        videos.hold.store(false, Ordering::SeqCst);
        core.resume(id.clone()).await.unwrap();
        let failed = until(&core, |d| matches!(d.state, DownloadState::Failed { .. })).await;
        let DownloadState::Failed { error } = failed.state else {
            unreachable!()
        };
        assert!(
            matches!(&error, GrabError::DiskFull { drive, .. } if drive.ends_with(':')),
            "{error:?}"
        );

        core.resume(id).await.unwrap();
        let done = until(&core, is_finished).await;
        let file = fs::read(folder.path.join(done.name)).unwrap();
        assert_eq!(file.last(), Some(&1), "it started again from nothing");
        core.shutdown().await;
    });
}

#[test]
fn a_list_from_the_version_before_videos_still_opens() {
    let folder = Folder::new();
    let connection = rusqlite::Connection::open(folder.database()).unwrap();
    let first = format!("BEGIN;{}COMMIT;", super::store::TABLES);
    connection.execute_batch(&first).unwrap();
    connection
        .execute_batch(
            "INSERT INTO downloads VALUES ('a', 1, 'https://example.org/a', 'example.org',
                 'C:\\x', 'a.zip', 'a.zip', '.grab-a.part', 10, 5, 1, NULL, NULL,
                 'paused', NULL, 0, 0, NULL);",
        )
        .unwrap();
    drop(connection);

    for _ in 0..2 {
        let records = Store::open(&folder.database()).unwrap().load().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(
            (records[0].name.as_str(), records[0].video),
            ("a.zip", None)
        );
    }
}

#[test]
fn a_changing_estimate_is_not_written_on_every_tick() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let videos = Arc::new(FakeVideos::default());
        videos.hold.store(true, Ordering::SeqCst);
        videos.wobble.store(true, Ordering::SeqCst);
        let core = with_videos(&folder, videos.clone());
        start_video(&core, &server.link("video"), Choice::Best).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let before = writes(&folder);
        tokio::time::sleep(Duration::from_secs(10)).await;
        let count = writes(&folder) - before;
        // One row, saved every five seconds.
        assert!((1..=3).contains(&count), "{count} writes in 10 s");
        core.shutdown().await;
    });
}

#[test]
fn only_grabs_own_folder_names_are_read_from_the_database() {
    let folder = Folder::new();
    let connection = rusqlite::Connection::open(folder.database()).unwrap();
    drop(Store::open(&folder.database()).unwrap());
    for (temporary, fine) in [
        (".grab-0a1f.part", true),
        (".grab-my photos.part", false),
        (".grab-.part", false),
        (".grab-../x.part", false),
        ("Documents", false),
    ] {
        connection
            .execute(
                "INSERT OR REPLACE INTO downloads (id, position, host, folder, name,
                     server_name, temporary, received_bytes, can_resume, status,
                     start_over, downloaded)
                 VALUES ('a', 1, 'h', 'f', 'n', 'n', ?1, 0, 1, 'paused', 0, 0)",
                [temporary],
            )
            .unwrap();
        let loaded = Store::open(&folder.database()).unwrap().load();
        assert_eq!(loaded.is_ok(), fine, "{temporary}");
    }
}

#[test]
fn a_page_that_refuses_grab_is_still_offered_to_the_helper() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let videos = Arc::new(FakeVideos::default());
        let core = with_videos(&folder, videos.clone());
        let check = async |status, kind, path: &str| {
            server.set(|s| (s.status, s.kind) = (status, kind));
            core.check_link(server.link(path), false).await
        };
        let html = Some("text/html; charset=utf-8");

        for (status, first_error) in [(403, GrabError::AccessDenied), (503, GrabError::Server)] {
            let found = check(status, html, &format!("video/{status}")).await;
            assert!(found.unwrap().video.is_some(), "{status}");
            // No video there either: the website's own answer is the truer one.
            let none = check(status, html, "page").await;
            assert_eq!(none.unwrap_err(), first_error);
        }
        let asked = videos.lookups.load(Ordering::SeqCst);
        // Not there at all, or not a page: the helper is not asked.
        for (status, kind, error) in [
            (404, html, GrabError::NotFound),
            (410, html, GrabError::NotFound),
            (403, None, GrabError::AccessDenied),
            (500, Some("application/zip"), GrabError::Server),
        ] {
            let found = check(status, kind, "video/gone").await;
            assert_eq!(found.unwrap_err(), error, "{status}");
        }
        assert_eq!(videos.lookups.load(Ordering::SeqCst), asked);
        core.shutdown().await;
    });
}

#[test]
fn a_finished_file_can_be_renamed_and_opened_if_it_is_harmless() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        start(&core, server.link("song.mp3")).await;
        let done = finished(&core).await;
        assert!(done.can_open);
        let id = done.id;
        assert_eq!(
            core.file_to_open(id.clone()).await.unwrap(),
            folder.path.join("song.mp3")
        );
        fs::write(folder.path.join("taken.mp3"), "theirs").unwrap();

        let rename = async |stem: &str| core.rename(id.clone(), stem.to_string()).await;
        assert_eq!(rename("taken").await, Err(GrabError::NameTaken));
        assert_eq!(rename("a:b").await, Err(GrabError::NameNotAllowed));
        assert_eq!(rename("song").await, Ok(()));
        assert_eq!(rename("My song").await, Ok(()));
        assert_eq!(list(&core).await[0].name, "My song.mp3");
        assert_eq!(folder.names(), ["My song.mp3", "taken.mp3"]);

        fs::remove_file(folder.path.join("My song.mp3")).unwrap();
        assert_eq!(rename("again").await, Err(GrabError::FileMissing));
        assert_eq!(
            core.file_to_open(id.clone()).await,
            Err(GrabError::FileMissing)
        );
        core.shutdown().await;
    });
}

#[test]
fn a_program_is_not_opened() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        start(&core, server.link("setup.exe")).await;
        let done = finished(&core).await;
        assert!(!done.can_open);
        let refused = core.file_to_open(done.id).await;
        assert_eq!(refused, Err(GrabError::OutOfDate));
        core.shutdown().await;
    });
}

#[test]
fn a_crash_in_the_middle_of_a_rename_is_put_right() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let first = core(&folder);
        start(&first, server.link("a.txt")).await;
        let id = finished(&first).await.id;
        first.crash().await;

        // The file has moved, and the list has not been told yet.
        let store = Store::open(&folder.database()).unwrap();
        store.set_renaming(Some((&id, "b.txt"))).unwrap();
        fs::rename(folder.path.join("a.txt"), folder.path.join("b.txt")).unwrap();

        let next = core(&folder);
        assert_eq!(list(&next).await[0].name, "b.txt");
        assert_eq!(store.renaming().unwrap(), None);
        next.shutdown().await;
    });
}

#[test]
fn a_copied_link_reaches_the_screens_once() {
    block_on(async {
        let folder = Folder::new();
        let core = core(&folder);
        let (send, receive) = mpsc::channel();
        core.watch(Box::new(move |update| {
            if let Update::CopiedLink { link } = update {
                let _ = send.send(link);
            }
        }))
        .await
        .unwrap();

        for text in [
            "https://a.test/1",
            "https://a.test/1\n",
            "a password",
            "https://a.test/2",
        ] {
            core.copied(text.to_string()).await;
        }

        let sent: Vec<String> = receive.try_iter().collect();
        assert_eq!(sent, ["https://a.test/1", "https://a.test/2"]);
        let shape = Update::CopiedLink { link: "l".into() };
        assert_eq!(
            serde_json::to_value(shape).unwrap(),
            serde_json::json!({ "type": "copiedLink", "link": "l" })
        );
        core.shutdown().await;
    });
}

#[test]
fn a_caught_download_starts_only_if_it_is_the_same_file() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        let core = core(&folder);
        let catch = async |name: Option<&str>, size| {
            let name = name.map(str::to_string);
            core.catch(server.link("file.bin"), name, size).await
        };

        assert_eq!(catch(None, Some(999)).await, Err(GrabError::FileChanged));
        server.set(|s| s.kind = Some("text/html"));
        assert_eq!(catch(None, None).await, Err(GrabError::FileChanged));
        server.set(|s| (s.kind, s.status) = (None, 403));
        assert_eq!(catch(None, None).await, Err(GrabError::AccessDenied));
        assert!(list(&core).await.is_empty());

        server.set(|s| s.status = 200);
        assert_eq!(catch(Some("../up/name.zip"), Some(1000)).await, Ok(()));
        let done = finished(&core).await;
        assert_eq!(done.name, "name.zip");
        assert_eq!(folder.names(), ["name.zip"]);
        core.shutdown().await;
    });
}

#[test]
fn a_link_from_chrome_waits_for_the_screens() {
    block_on(async {
        let folder = Folder::new();
        let core = core(&folder);
        assert_eq!(
            core.offer_from_chrome("file:///c:/x".to_string(), None)
                .await,
            Err(GrabError::InvalidLink)
        );
        core.offer_from_chrome("https://a.test/early".to_string(), None)
            .await
            .unwrap();

        let (send, receive) = mpsc::channel();
        let watch = || {
            let send = send.clone();
            Box::new(move |update| {
                if let Update::FromChrome { link, .. } = update {
                    let _ = send.send(link);
                }
            })
        };
        core.watch(watch()).await.unwrap();
        core.offer_from_chrome("https://a.test/later".to_string(), None)
            .await
            .unwrap();
        // A screen that reloads is not given an old link again.
        core.watch(watch()).await.unwrap();

        let sent: Vec<String> = receive.try_iter().collect();
        assert_eq!(sent, ["https://a.test/early", "https://a.test/later"]);
        core.shutdown().await;
    });
}

#[test]
fn a_sign_in_goes_only_with_the_link_chrome_sent() {
    block_on(async {
        let (server, folder) = (Server::new(1000), Folder::new());
        server.set(|s| s.kind = Some("text/html"));
        let videos = Arc::new(FakeVideos::default());
        let core = with_videos(&folder, videos.clone());
        let sign_in = SignIn::new(vec![Cookie {
            name: "SID".into(),
            value: "very-secret".into(),
            domain: ".youtube.com".into(),
            path: "/".into(),
            secure: true,
            expires: None,
        }]);
        let link = server.link("video");
        core.offer_from_chrome(link.clone(), sign_in.clone())
            .await
            .unwrap();
        // The fake remembers by address alone, so each check is a new lookup.
        let check = async |link: &str, from_chrome| {
            *videos.remembered.lock().unwrap() = None;
            core.check_link(link.to_string(), from_chrome)
                .await
                .unwrap()
        };

        // Typed or pasted, the same address goes without it.
        check(&link, false).await;
        check(&server.link("video2"), true).await;
        let checked = check(&link, true).await;
        core.add(checked.check_id, Some(Choice::Best))
            .await
            .unwrap();
        finished(&core).await;
        assert_eq!(
            *videos.signed.lock().unwrap(),
            [None, None, sign_in.clone(), sign_in]
        );
        // Once a download has the cookies, Grab lets go of the link's.
        check(&link, true).await;
        assert_eq!(videos.signed.lock().unwrap().last(), Some(&None));

        core.shutdown().await;
        let database = fs::read(folder.database()).unwrap();
        assert!(!database.windows(11).any(|at| at == b"very-secret"));
    });
}
