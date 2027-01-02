//! The helper with `stand-in.mjs` in yt-dlp's place. Needs Node, as the
//! screens' tools do.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread::sleep;
use std::time::{Duration, Instant};

use tauri::async_runtime::{block_on, spawn};

use super::Videos;
use super::ytdlp::Programs;
use crate::downloads::{
    Choice, Cookie, Core, Download, DownloadState, GrabError, Request, Shared, SignIn, Update,
    VideoHelper,
};
use crate::shared::testing::Folder;

struct Stand {
    folder: Folder,
    videos: Arc<Videos>,
}

fn stand_in(folder: &Folder) -> Arc<Videos> {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/media/stand-in.mjs");
    Arc::new(Videos::new(Programs {
        ytdlp: "node".into(),
        first: vec![script.into(), folder.path.join("log").into()],
        deno: "node".into(),
        ffmpeg: "node".into(),
        scratch: folder.path.join("scratch"),
    }))
}

impl Stand {
    fn new() -> Stand {
        let folder = Folder::new();
        fs::create_dir(folder.path.join("part")).unwrap();
        let videos = stand_in(&folder);
        Stand { folder, videos }
    }

    fn link(mode: &str) -> String {
        format!("https://example.org/watch?m={mode}&list=1")
    }

    fn request(&self, mode: &str, choice: Choice) -> Request {
        Request {
            link: Stand::link(mode),
            choice,
            folder: self.folder.path.join("part"),
            sign_in: None,
        }
    }

    fn runs(&self) -> String {
        fs::read_to_string(self.folder.path.join("log")).unwrap_or_default()
    }

    fn beats(&self) -> u64 {
        let beat = fs::metadata(self.folder.path.join("log.beat"));
        beat.map(|found| found.len()).unwrap_or(0)
    }

    /// Once this returns, the helper's child is running.
    fn wait_for_child(&self) {
        let began = Instant::now();
        while self.beats() == 0 {
            assert!(began.elapsed() < Duration::from_secs(20), "no child");
            sleep(Duration::from_millis(20));
        }
    }

    fn assert_child_is_dead(&self) {
        let before = self.beats();
        sleep(Duration::from_millis(500));
        assert_eq!(self.beats(), before, "a program was left running");
    }
}

#[test]
fn a_video_is_looked_up_once_and_downloaded_from_that() {
    block_on(async {
        let stand = Stand::new();
        let link = Stand::link("ok");
        let found = stand
            .videos
            .clone()
            .look_up(link.clone(), None)
            .await
            .unwrap();
        assert_eq!((found.title.as_str(), found.seconds), ("A title", Some(3)));
        assert!(found.in_playlist);
        assert!(stand.videos.remembered(&link, None).is_some());
        assert!(
            stand
                .videos
                .remembered(&Stand::link("other"), None)
                .is_none()
        );

        let progress = Shared::default();
        let request = stand.request("ok", Choice::Best);
        let videos = stand.videos.clone();
        videos.download(request, progress.clone()).await.unwrap();
        assert_eq!(stand.runs(), "lookup\ndownload\n");
        let done = progress.lock();
        assert_eq!((done.received, done.total), (1200, Some(1200)));
        assert!(done.joining);
        let part = stand.folder.path.join("part");
        assert_eq!(fs::metadata(part.join("video.mp4")).unwrap().len(), 1200);
        // The lookup holds private links, so it does not stay on disk.
        assert!(!part.join("info.json").exists());
        let scratch = fs::read_dir(stand.folder.path.join("scratch")).unwrap();
        assert_eq!(scratch.count(), 0, "a run left its folder");
    });
}

#[test]
fn expired_links_are_looked_up_again_once() {
    block_on(async {
        let stand = Stand::new();
        let link = Stand::link("expired");
        stand.videos.clone().look_up(link, None).await.unwrap();
        let request = stand.request("expired", Choice::Sound);
        let videos = stand.videos.clone();
        videos.download(request, Shared::default()).await.unwrap();
        assert_eq!(stand.runs(), "lookup\ndownload\nlookup\ndownload\n");
        assert!(stand.folder.path.join("part/sound.m4a").is_file());
    });
}

#[test]
fn a_failed_lookup_says_why_and_is_not_remembered() {
    block_on(async {
        let stand = Stand::new();
        let link = Stand::link("private");
        let found = stand.videos.clone().look_up(link.clone(), None).await;
        assert_eq!(found.unwrap_err(), GrabError::VideoGone);
        assert!(stand.videos.remembered(&link, None).is_none());
    });
}

#[test]
fn stopping_ends_the_helper_and_what_it_started() {
    block_on(async {
        let stand = Stand::new();
        let videos = stand.videos.clone();
        let progress = Shared::default();
        let work = videos.download(stand.request("slow", Choice::Best), progress);
        let task = spawn(work);
        stand.wait_for_child();
        task.abort();
        let _ = task.await;
        stand.assert_child_is_dead();
        // What had arrived is there to carry on from.
        let part = stand.folder.path.join("part/video.mp4.f137.part");
        assert_eq!(fs::metadata(part).unwrap().len(), 200);
        // The lookup holds private links, and does not stay behind.
        assert!(!stand.folder.path.join("part/info.json").exists());
    });
}

/// Stops a download part way, then carries on in a Grab that has to look the
/// video up again. Returns the finished file, and whether it started over.
async fn resumed(mode: &str) -> (Vec<u8>, bool) {
    let stand = Stand::new();
    let videos = stand.videos.clone();
    let work = videos.download(stand.request(mode, Choice::Best), Shared::default());
    let task = spawn(work);
    stand.wait_for_child();
    task.abort();
    let _ = task.await;

    let progress = Shared::default();
    let request = stand.request(mode, Choice::Best);
    let later = stand_in(&stand.folder);
    later.download(request, progress.clone()).await.unwrap();
    let started_over = progress.lock().started_over;
    let file = fs::read(stand.folder.path.join("part/video.mp4")).unwrap();
    (file, started_over)
}

#[test]
fn another_format_is_not_joined_to_the_old_part() {
    block_on(async {
        let (file, started_over) = resumed("other-format").await;
        assert!(file == vec![b'b'; 800], "the two formats were joined");
        assert!(started_over);
    });
}

#[test]
fn a_format_of_another_size_starts_again() {
    block_on(async {
        // None of the bytes kept from the run that expected 800, not 900.
        let (file, started_over) = resumed("other-size").await;
        assert_eq!(file.len(), 900);
        assert!(started_over, "the old part was carried on");
    });
}

/// Run by the test below, in a process of its own, which it kills.
#[test]
#[ignore = "only runs as the child of the crash test"]
fn helper_runs_until_killed() {
    let folder = Folder {
        path: PathBuf::from(std::env::var_os("GRAB_STAND").unwrap()),
    };
    block_on(async {
        let videos = stand_in(&folder);
        let _ = videos.look_up(Stand::link("hang"), None).await;
    });
}

#[test]
fn a_crash_leaves_no_helper_running() {
    let stand = Stand::new();
    let mut grab = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "media::tests::helper_runs_until_killed",
            "--ignored",
        ])
        .env("GRAB_STAND", &stand.folder.path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    stand.wait_for_child();
    // As Task Manager would: nothing gets to tidy up.
    grab.kill().unwrap();
    grab.wait().unwrap();
    stand.assert_child_is_dead();
}

fn sign_in() -> Option<SignIn> {
    SignIn::new(vec![Cookie {
        name: "SID".into(),
        value: "very-secret".into(),
        domain: ".youtube.com".into(),
        path: "/".into(),
        secure: true,
        expires: Some(2_000_000_000),
    }])
}

/// Every file under `folder`, with what it holds.
fn files(folder: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => found.extend(files(&path)),
            false => found.push((path.clone(), fs::read(path).unwrap())),
        }
    }
    found
}

#[test]
fn a_sign_in_reaches_only_its_own_runs_and_no_file_stays() {
    block_on(async {
        let stand = Stand::new();
        let link = Stand::link("ok");
        let videos = stand.videos.clone();
        videos
            .clone()
            .look_up(link.clone(), sign_in())
            .await
            .unwrap();
        // The same address without it is another lookup.
        assert!(videos.remembered(&link, None).is_none());
        assert!(videos.remembered(&link, sign_in().as_ref()).is_some());

        let mut request = stand.request("ok", Choice::Best);
        request.sign_in = sign_in();
        let run = videos.clone().download(request, Shared::default());
        run.await.unwrap();

        let given = fs::read_to_string(stand.folder.path.join("log.cookies")).unwrap();
        let line = ".youtube.com\tTRUE\t/\tTRUE\t2000000000\tSID\tvery-secret\r\n";
        assert_eq!(given.matches("# Netscape HTTP Cookie File\r\n").count(), 2);
        assert_eq!(given.matches(line).count(), 2);
        let scratch = stand.folder.path.join("scratch");
        for file in given.lines().filter(|line| line.ends_with("cookies.txt")) {
            assert!(PathBuf::from(file).starts_with(&scratch), "{file}");
        }
        assert!(files(&scratch).is_empty(), "a file stayed behind");
        let saved = files(&stand.folder.path.join("part"));
        let leaked = |bytes: &[u8]| bytes.windows(11).any(|at| at == b"very-secret");
        assert!(
            !saved.iter().any(|(_, bytes)| leaked(bytes)),
            "in the save folder"
        );

        // Without one, yt-dlp is told to use none: the stand-in checks that.
        videos.clone().look_up(link, None).await.unwrap();
        let again = fs::read_to_string(stand.folder.path.join("log.cookies")).unwrap();
        assert_eq!(again, given);
    });
}

#[test]
fn stopping_removes_the_cookie_file() {
    block_on(async {
        let stand = Stand::new();
        let videos = stand.videos.clone();
        let mut request = stand.request("slow", Choice::Best);
        request.sign_in = sign_in();
        let task = spawn(videos.download(request, Shared::default()));
        stand.wait_for_child();
        task.abort();
        let _ = task.await;
        stand.assert_child_is_dead();
        assert!(files(&stand.folder.path.join("scratch")).is_empty());
    });
}

/// A web page at every address, for the list to hand to the helper.
fn page() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = Vec::new();
            let mut byte = [0];
            while !request.ends_with(b"\r\n\r\n") && stream.read_exact(&mut byte).is_ok() {
                request.push(byte[0]);
            }
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    address
}

/// The first download, once it is as `wanted` says.
fn first(updates: &Receiver<Update>, wanted: impl Fn(&DownloadState) -> bool) -> Download {
    let began = Instant::now();
    loop {
        assert!(began.elapsed() < Duration::from_secs(30), "never so");
        if let Ok(Update::List { downloads }) = updates.recv_timeout(Duration::from_secs(1))
            && let Some(download) = downloads.into_iter().next()
            && wanted(&download.state)
        {
            return download;
        }
    }
}

#[test]
fn a_signed_in_video_leaves_no_cookie_behind() {
    let clean = |text: &[u8]| !text.windows(11).any(|at| at == b"very-secret");
    block_on(async {
        let site = page();
        for mode in ["ok", "slow", "fails", "refused"] {
            let stand = Stand::new();
            let (save, data) = (
                stand.folder.path.join("save"),
                stand.folder.path.join("data"),
            );
            fs::create_dir(&save).unwrap();
            fs::create_dir(&data).unwrap();
            let none = stand.folder.path.join("none.exe");
            let videos = stand.videos.clone();
            let core = Core::new(none, save.clone(), &data.join("grab.db"), videos).unwrap();
            let (send, updates) = mpsc::channel();
            let sink = Box::new(move |update| {
                let _ = send.send(update);
            });
            core.watch(sink).await.unwrap();

            let link = format!("{site}/watch?m={mode}");
            core.offer_from_chrome(link.clone(), sign_in())
                .await
                .unwrap();
            match core.check_link(link, true).await {
                Err(error) => {
                    assert_eq!(mode, "refused");
                    let shown = format!("{error:?} {}", serde_json::to_string(&error).unwrap());
                    assert!(clean(shown.as_bytes()), "{shown}");
                }
                Ok(check) => {
                    core.add(check.check_id, Some(Choice::Best)).await.unwrap();
                    let download = match mode {
                        "ok" => first(&updates, |s| matches!(s, DownloadState::Finished { .. })),
                        "fails" => first(&updates, |s| matches!(s, DownloadState::Failed { .. })),
                        _ => {
                            stand.wait_for_child();
                            let running = first(&updates, |_| true);
                            core.pause(running.id).await.unwrap();
                            first(&updates, |s| matches!(s, DownloadState::Paused { .. }))
                        }
                    };
                    let shown = format!("{download:?}");
                    assert!(clean(shown.as_bytes()), "{shown}");
                }
            }
            core.shutdown().await;

            // It was signed in, or this would prove nothing.
            let given = fs::read(stand.folder.path.join("log.cookies")).unwrap();
            assert!(!clean(&given), "{mode}");
            for (path, bytes) in files(&save).into_iter().chain(files(&data)) {
                assert!(clean(&bytes), "{mode}: {}", path.display());
            }
            let scratch = stand.folder.path.join("scratch");
            assert!(files(&scratch).is_empty(), "{mode}: a file stayed behind");
            let seen = stand.folder.path.join("log.leaked").exists();
            assert!(
                !seen,
                "{mode}: a cookie was in the save folder during the run"
            );
        }
    });
}
