//! Runs yt-dlp. Options: https://github.com/yt-dlp/yt-dlp#usage-and-options
//!
//! Everything it prints is untrusted and read with a limit. Nothing of it is
//! logged, because it holds links and titles.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, BufReader};
use tokio::process::Command;

use super::tree::Tree;
use crate::downloads::GrabError;
use crate::shared::{process, random_hex};

/// Nothing of the user's is read, nothing is run or updated, and no code is
/// fetched from elsewhere.
const ALWAYS: [&str; 15] = [
    "--ignore-config",
    "--no-plugin-dirs",
    "--no-exec",
    "--no-update",
    "--no-cache-dir",
    "--no-remote-components",
    "--no-cookies",
    "--no-cookies-from-browser",
    "--no-playlist",
    "--no-js-runtimes",
    // An empty proxy means none.
    "--proxy=",
    "--encoding=utf-8",
    "--color=never",
    "--socket-timeout=15",
    "--no-mtime",
];

/// Where the programs are.
pub struct Programs {
    pub ytdlp: PathBuf,
    /// Arguments before all others. Tests name a stand-in script here.
    pub first: Vec<OsString>,
    pub deno: PathBuf,
    pub ffmpeg: PathBuf,
    /// For what the helpers unpack while they run. Emptied at start.
    pub scratch: PathBuf,
}

/// A file or folder that is removed when this is dropped.
pub struct Removed(pub PathBuf);

impl Drop for Removed {
    fn drop(&mut self) {
        let _ = if self.0.is_dir() {
            fs::remove_dir_all(&self.0)
        } else {
            fs::remove_file(&self.0)
        };
    }
}

impl Programs {
    fn command(&self, temporary: &Path) -> Command {
        let mut runtime = OsString::from("deno:");
        runtime.push(&self.deno);
        let mut command = process::command(&self.ytdlp);
        command
            .args(&self.first)
            .args(ALWAYS)
            .arg("--js-runtimes")
            .arg(runtime)
            .arg("--ffmpeg-location")
            .arg(&self.ffmpeg)
            .env("TEMP", temporary)
            .env("TMP", temporary)
            .env("DENO_DIR", self.scratch.join("deno"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Runs yt-dlp with `arguments`, in `folder` if one is given, and passes
    /// each line it prints to `line`.
    pub async fn run(
        &self,
        arguments: impl IntoIterator<Item = OsString>,
        folder: Option<&Path>,
        longest_line: u64,
        mut line: impl FnMut(&[u8]),
    ) -> Result<(), GrabError> {
        let missing = [&self.ytdlp, &self.deno, &self.ffmpeg]
            .iter()
            .any(|program| !program.is_file() && program.parent() != Some(Path::new("")));
        if missing {
            return Err(GrabError::VideoHelper);
        }
        let name = random_hex(8).ok_or(GrabError::Unknown)?;
        // Declared before the tree, so removed after the programs are gone. A
        // killed yt-dlp.exe cannot remove what it unpacked, so it unpacks here.
        let temporary = Removed(self.scratch.join(name));
        fs::create_dir_all(&temporary.0).map_err(|_| GrabError::CannotWrite)?;
        let mut command = self.command(&temporary.0);
        command.args(arguments);
        command.current_dir(folder.unwrap_or(&temporary.0));

        let mut tree = Tree::spawn(command).map_err(|_| GrabError::VideoHelper)?;
        let stdout = tree.child.stdout.take().ok_or(GrabError::VideoHelper)?;
        let stderr = tree.child.stderr.take().ok_or(GrabError::VideoHelper)?;
        // Both are read at once: a full pipe would stop the program.
        let errors = tauri::async_runtime::spawn(async move {
            let mut last = None;
            each_line(stderr, 4096, |text| {
                if text.starts_with(b"ERROR:") {
                    last = Some(reason(&String::from_utf8_lossy(text)));
                }
            })
            .await;
            last
        });
        each_line(stdout, longest_line, &mut line).await;
        let status = tree.child.wait().await;
        if status.is_ok_and(|status| status.success()) {
            return Ok(());
        }
        Err(errors
            .await
            .ok()
            .flatten()
            .unwrap_or(GrabError::VideoHelper))
    }
}

/// A line longer than `longest` arrives in pieces, so no more is ever held.
async fn each_line(stream: impl AsyncRead + Unpin, longest: u64, mut line: impl FnMut(&[u8])) {
    let mut reader = BufReader::new(stream);
    let mut text = Vec::new();
    while let Ok(1..) = (&mut reader)
        .take(longest)
        .read_until(b'\n', &mut text)
        .await
    {
        line(text.trim_ascii_end());
        text.clear();
    }
}

/// What an error line means. The words are from yt-dlp 2026.12.12; one it
/// does not know is taken for a helper that is too old.
fn reason(line: &str) -> GrabError {
    let line = line.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| line.contains(word));
    // Order matters: a private video's message also asks to sign in.
    if says(&["not a bot", "http error 429"]) {
        GrabError::RobotCheck
    } else if says(&[
        "private video",
        "video unavailable",
        "has been removed",
        "video is not available",
        "video not available",
        "http error 404",
        "http error 410",
    ]) {
        GrabError::VideoGone
    } else if says(&[
        "sign in",
        "log in",
        "login",
        "registered users",
        "--cookies",
    ]) {
        GrabError::SignInNeeded
    } else if says(&[
        "unsupported url",
        "no video formats",
        "no video could be found",
    ]) {
        GrabError::NoVideo
    } else if says(&["live event", "premieres in"]) {
        GrabError::LiveVideo
    } else if says(&["no space left", "errno 28"]) {
        // The manager knows the drive.
        GrabError::DiskFull {
            drive: String::new(),
            needed_bytes: None,
        }
    } else if says(&[
        "unable to open for writing",
        "unable to write",
        "permission denied",
    ]) {
        GrabError::CannotWrite
    } else if says(&["http error 403", "geo restriction"]) {
        GrabError::AccessDenied
    } else if says(&["http error 5"]) {
        GrabError::Server
    } else if says(&[
        "getaddrinfo",
        "timed out",
        "connection",
        "unable to download",
    ]) {
        GrabError::Network
    } else {
        GrabError::VideoHelper
    }
}

#[cfg(test)]
mod tests {
    use super::{GrabError, reason};

    #[test]
    fn error_lines_are_understood() {
        for (line, expected) in [
            (
                "ERROR: [youtube] x: Sign in to confirm you\u{2019}re not a bot. Use --cookies",
                GrabError::RobotCheck,
            ),
            (
                "ERROR: [youtube] x: Private video. Sign in if you've been granted access",
                GrabError::VideoGone,
            ),
            (
                "ERROR: [x] x: This video is only available for registered users",
                GrabError::SignInNeeded,
            ),
            (
                "ERROR: Unsupported URL: https://example.org/",
                GrabError::NoVideo,
            ),
            (
                "ERROR: unable to download video data: HTTP Error 403: Forbidden",
                GrabError::AccessDenied,
            ),
            (
                "ERROR: [generic] Unable to download webpage: getaddrinfo failed",
                GrabError::Network,
            ),
            ("ERROR: something new", GrabError::VideoHelper),
        ] {
            assert_eq!(reason(line), expected, "{line}");
        }
    }
}
