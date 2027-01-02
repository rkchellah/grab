//! Videos from web pages, fetched by yt-dlp with Deno and FFmpeg.
//! The list, queue and database are in `downloads`.

mod formats;
#[cfg(test)]
mod tests;
mod tree;
mod ytdlp;

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use reqwest::Url;
use tokio::time::timeout;

use crate::downloads::{Boxed, Found, GrabError, Request, Shared, SignIn, VideoHelper};
use formats::{Looked, Selection};
use ytdlp::Programs;

/// How long one lookup may take.
const LOOKUP: Duration = Duration::from_secs(60);
/// How long a lookup is used again. Its media links expire after some hours.
const REMEMBERED: Duration = Duration::from_secs(5 * 60);
/// In a download's folder: what its partial files were made from.
const MADE_FROM: &str = "formats";
/// A real lookup is tens of kilobytes.
const LARGEST_LOOKUP: u64 = 16 * 1024 * 1024;

/// A successful lookup. Its JSON is a secret: it holds private links, and
/// yt-dlp puts cookies in it (`info_dict['cookies']`, `_calc_headers` in
/// `yt_dlp/YoutubeDL.py` 2026.12.12, line 2721). So it stays in memory, except
/// as a file in the private scratch folder while yt-dlp reads it, and has no
/// `Debug` that could show it.
struct Lookup {
    link: String,
    /// What it was looked up with. Its answer holds those cookies.
    sign_in: Option<SignIn>,
    at: Instant,
    json: Vec<u8>,
    looked: Looked,
}

struct Videos {
    programs: Programs,
    /// Sites block many requests at once, so lookups take turns.
    turn: tokio::sync::Mutex<()>,
    newest: Mutex<Option<Arc<Lookup>>>,
}

/// The video helper for the programs in `folder`, beside Grab.
pub fn helper(folder: &Path, scratch: &Path) -> Arc<dyn VideoHelper> {
    // Left behind if Grab died while a helper ran.
    let _ = fs::remove_dir_all(scratch);
    Arc::new(Videos::new(Programs {
        ytdlp: folder.join("yt-dlp.exe"),
        first: Vec::new(),
        deno: folder.join("deno.exe"),
        ffmpeg: folder.join("ffmpeg.exe"),
        scratch: scratch.to_path_buf(),
    }))
}

impl Videos {
    fn new(programs: Programs) -> Videos {
        Videos {
            programs,
            turn: tokio::sync::Mutex::new(()),
            newest: Mutex::new(None),
        }
    }

    fn newest(&self) -> std::sync::MutexGuard<'_, Option<Arc<Lookup>>> {
        self.newest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn recent(&self, link: &str, sign_in: Option<&SignIn>) -> Option<Arc<Lookup>> {
        self.newest().clone().filter(|lookup| {
            lookup.link == link
                && lookup.sign_in.as_ref() == sign_in
                && lookup.at.elapsed() < REMEMBERED
        })
    }

    async fn fetch(&self, link: &str, sign_in: Option<&SignIn>) -> Result<Arc<Lookup>, GrabError> {
        let _turn = self.turn.lock().await;
        let mut json = Vec::new();
        // A playlist's videos are not looked up one by one.
        let mut arguments: Vec<OsString> = ["--flat-playlist", "-J", "--"].map(Into::into).into();
        // After `--`, so that a link is never read as an option.
        arguments.push(link.into());
        let run = self
            .programs
            .run(arguments, None, sign_in, LARGEST_LOOKUP, |line| {
                if !line.is_empty() {
                    json = line.to_vec();
                }
            });
        timeout(LOOKUP, run)
            .await
            .map_err(|_| GrabError::Network)??;
        let in_playlist =
            Url::parse(link).is_ok_and(|url| url.query_pairs().any(|(key, _)| key == "list"));
        let lookup = Arc::new(Lookup {
            link: link.to_string(),
            sign_in: sign_in.cloned(),
            at: Instant::now(),
            looked: formats::parse(&json, in_playlist)?,
            json,
        });
        *self.newest() = Some(lookup.clone());
        Ok(lookup)
    }

    /// Downloads from a lookup, without asking the site's page again.
    async fn take(
        &self,
        lookup: &Lookup,
        request: &Request,
        progress: &Shared,
    ) -> Result<(), GrabError> {
        let selection = lookup.looked.selection(request.choice)?;
        prepare(&request.folder, selection, progress)?;
        // Never in the save folder: a signed-in lookup holds the cookies.
        // Removed when this ends or is stopped, after the programs are gone.
        let info = self.programs.private_file("json", &lookup.json)?;

        let mut arguments: Vec<OsString> = vec!["--load-info-json".into(), info.0.clone().into()];
        let rest = [
            "--continue",
            "--newline",
            "--progress",
            "--progress-template",
            "download:GRAB|%(info.format_id)s|%(progress.status)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s",
            "--progress-template",
            "postprocess:GRABPP|%(progress.postprocessor)s",
            "-f",
            &selection.format,
        ];
        arguments.extend(rest.map(Into::into));
        let after: &[&str] = match request.choice.ending() {
            "m4a" => &["-x", "--audio-format", "m4a", "-o", "sound.%(ext)s"],
            _ => &[
                "--merge-output-format",
                "mp4",
                "--remux-video",
                "mp4",
                "-o",
                "video.%(ext)s",
            ],
        };
        arguments.extend(after.iter().map(Into::into));

        let mut parts = Parts::new(selection.format.split('+').count());
        self.programs
            .run(
                arguments,
                Some(&request.folder),
                request.sign_in.as_ref(),
                4096,
                |line| parts.read(&String::from_utf8_lossy(line), &mut progress.lock()),
            )
            .await?;
        if !request.folder.join(request.choice.file_name()).is_file() {
            return Err(GrabError::VideoHelper);
        }
        Ok(())
    }
}

/// Empties the folder unless what is in it was made from the same formats.
/// yt-dlp would carry on any partial file of the same name, and for a single
/// format the name does not say which format it is, so two videos would be
/// joined into one broken file (BUG-0008).
fn prepare(folder: &Path, selection: &Selection, progress: &Shared) -> Result<(), GrabError> {
    let made_from = folder.join(MADE_FROM);
    let same = fs::read_to_string(&made_from).is_ok_and(|earlier| selection.continues(&earlier));
    if !same {
        let used = fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some());
        if used {
            fs::remove_dir_all(folder)
                .and_then(|()| fs::create_dir(folder))
                .map_err(|_| GrabError::CannotWrite)?;
            let mut progress = progress.lock();
            progress.received = 0;
            progress.started_over = true;
        }
    }
    fs::write(made_from, selection.describe()).map_err(|_| GrabError::CannotWrite)
}

/// The bytes of each part, from the progress lines.
struct Parts {
    expected: usize,
    /// Format id, bytes received and size.
    seen: Vec<(String, u64, Option<u64>)>,
}

impl Parts {
    fn new(expected: usize) -> Parts {
        Parts {
            expected,
            seen: Vec::new(),
        }
    }

    fn read(&mut self, line: &str, progress: &mut crate::downloads::VideoProgress) {
        let fields: Vec<&str> = line.split('|').collect();
        match fields[..] {
            // Moving the finished file is not joining.
            ["GRABPP", step] => progress.joining |= step != "MoveFiles",
            ["GRAB", id, status, received, total, estimate, speed] => {
                // `NA` for what is not known.
                let number = |text: &str| text.parse::<f64>().ok().map(|n| n as u64);
                let size = number(total).or_else(|| number(estimate));
                // A part that was already complete says only its size.
                let received = number(received).or(size.filter(|_| status == "finished"));
                let part = (id.to_string(), received.unwrap_or(0), size);
                match self.seen.iter().position(|seen| seen.0 == part.0) {
                    Some(at) => self.seen[at] = part,
                    None if self.seen.len() < self.expected => self.seen.push(part),
                    None => return,
                }
                let sum = self.seen.iter().map(|part| part.1).sum();
                // Never goes back, such as when the second part starts.
                progress.received = progress.received.max(sum);
                progress.total = (self.seen.len() == self.expected)
                    .then(|| self.seen.iter().map(|part| part.2).sum())
                    .flatten();
                progress.speed = number(speed).unwrap_or(0);
            }
            _ => {}
        }
    }
}

impl VideoHelper for Videos {
    fn remembered(&self, link: &str, sign_in: Option<&SignIn>) -> Option<Found> {
        let lookup = self.recent(link, sign_in);
        lookup.map(|lookup| lookup.looked.found.clone())
    }

    fn look_up(
        self: Arc<Self>,
        link: String,
        sign_in: Option<SignIn>,
    ) -> Boxed<Result<Found, GrabError>> {
        Box::pin(async move {
            let lookup = self.fetch(&link, sign_in.as_ref()).await?;
            Ok(lookup.looked.found.clone())
        })
    }

    fn download(
        self: Arc<Self>,
        request: Request,
        progress: Shared,
    ) -> Boxed<Result<(), GrabError>> {
        Box::pin(async move {
            let sign_in = request.sign_in.as_ref();
            if let Some(lookup) = self.recent(&request.link, sign_in) {
                match self.take(&lookup, &request, &progress).await {
                    // The remembered media links may have expired. Look again.
                    Err(GrabError::AccessDenied | GrabError::VideoGone | GrabError::Network) => {}
                    ended => return ended,
                }
            }
            let lookup = self.fetch(&request.link, sign_in).await?;
            self.take(&lookup, &request, &progress).await
        })
    }
}
