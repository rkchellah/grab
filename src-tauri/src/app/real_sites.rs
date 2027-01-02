//! Videos from the real sites, through the whole of Grab but its window.
//! Run by hand after `npm run fetch:programs`, with the links, separated by
//! spaces, in `GRAB_VIDEO_LINKS`:
//!
//! cargo test --manifest-path src-tauri/Cargo.toml real_sites -- --ignored --nocapture
//!
//! It prints no link and no title. The files are deleted afterwards.

use std::path::Path;
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tauri::async_runtime::block_on;

use crate::downloads::{Choice, Core, Download, DownloadState, Update};
use crate::media;
use crate::shared::testing::Folder;

async fn first(core: &Core) -> Download {
    let (send, receive) = mpsc::channel();
    let sink = Box::new(move |update| {
        let _ = send.send(update);
    });
    core.watch(sink).await.unwrap();
    match receive.try_recv().unwrap() {
        Update::List { mut downloads } => downloads.pop().unwrap(),
        other => panic!("expected the list, got {other:?}"),
    }
}

fn running(program: &str) -> bool {
    let filter = format!("IMAGENAME eq {program}");
    let found = Command::new("tasklist")
        .args(["/NH", "/FI", &filter])
        .output()
        .unwrap();
    String::from_utf8_lossy(&found.stdout).contains(program)
}

/// The codecs and size of the picture and sound in a file.
fn streams(ffmpeg: &Path, file: &Path) -> String {
    let told = Command::new(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&told.stderr)
        .lines()
        .filter_map(|line| {
            line.split_once(": Video: ")
                .or(line.split_once(": Audio: "))
        })
        .map(|(_, rest)| {
            rest.split([' ', ','])
                .next()
                .unwrap_or_default()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

#[test]
#[ignore = "asks real websites"]
fn videos_from_the_real_sites() {
    let links = std::env::var("GRAB_VIDEO_LINKS").unwrap();
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
    block_on(async {
        for (number, link) in links.split_whitespace().enumerate() {
            let folder = Folder::new();
            let scratch = Folder::new();
            let videos = media::helper(&programs, &scratch.path);
            let aria2 = programs.join("aria2c.exe");
            let core = Core::new(aria2, folder.path.clone(), &folder.database(), videos).unwrap();

            let began = Instant::now();
            let check = match core.check_link(link.to_string(), false).await {
                Ok(check) => check,
                Err(error) => {
                    println!("site {number}: {error:?}");
                    core.shutdown().await;
                    continue;
                }
            };
            let found = check.video.unwrap();
            println!(
                "site {number}: looked up in {} s, {} s long, name of {} characters, {:?}",
                began.elapsed().as_secs(),
                found.seconds.unwrap_or(0),
                check.name.chars().count(),
                found.choices
            );

            for offer in &found.choices {
                // The lookup is remembered, so the site is not asked again.
                let check = core.check_link(link.to_string(), false).await.unwrap();
                core.add(check.check_id, Some(offer.choice)).await.unwrap();
                let mut paused = offer.choice != Choice::Best;
                let began = Instant::now();
                let done = loop {
                    let download = first(&core).await;
                    match download.state {
                        DownloadState::Finished { .. } => break Some(download),
                        DownloadState::Failed { error } => {
                            println!("  {:?}: {error:?}", offer.choice);
                            core.remove(download.id).await.unwrap();
                            break None;
                        }
                        DownloadState::Running { .. } if !paused && download.received_bytes > 0 => {
                            paused = true;
                            core.pause(download.id.clone()).await.unwrap();
                            assert!(!running("yt-dlp.exe") && !running("ffmpeg.exe"));
                            let at = first(&core).await.received_bytes;
                            println!("  paused at {at} bytes, nothing left running");
                            core.resume(download.id).await.unwrap();
                        }
                        _ => {}
                    }
                    assert!(began.elapsed() < Duration::from_secs(600), "too slow");
                    tokio::time::sleep(Duration::from_millis(200)).await;
                };
                if let Some(done) = done {
                    let file = folder.path.join(&done.name);
                    // Plays it through, which a mix of two formats does not.
                    let played = Command::new(programs.join("ffmpeg.exe"))
                        .args(["-v", "error", "-i"])
                        .arg(&file)
                        .args(["-f", "null", "-"])
                        .output()
                        .unwrap();
                    let errors = String::from_utf8_lossy(&played.stderr).lines().count();
                    println!("    plays through with {errors} errors from FFmpeg");
                    println!(
                        "  {:?}: {} bytes, {}, paused on the way: {}",
                        offer.choice,
                        done.received_bytes,
                        streams(&programs.join("ffmpeg.exe"), &file),
                        paused && offer.choice == Choice::Best,
                    );
                }
            }
            assert_eq!(
                folder.names().len(),
                folder
                    .names()
                    .iter()
                    .filter(|n| !n.starts_with(".grab-"))
                    .count()
            );
            core.shutdown().await;
            assert!(!running("yt-dlp.exe") && !running("deno.exe") && !running("ffmpeg.exe"));
        }
    });
}
