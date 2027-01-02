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
use crate::downloads::{GrabError, SignIn};
use crate::shared::{process, random_hex};

/// Nothing of the user's is read, nothing is run or updated, and no code is
/// fetched from elsewhere. Cookies are settled for each run.
const ALWAYS: [&str; 14] = [
    "--ignore-config",
    "--no-plugin-dirs",
    "--no-exec",
    "--no-update",
    "--no-cache-dir",
    "--no-remote-components",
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
    /// A new file in the scratch folder, which only this user's programs can
    /// read, removed when the value is dropped. What a crash leaves is cleared
    /// at the next start.
    pub fn private_file(&self, ending: &str, contents: &[u8]) -> Result<Removed, GrabError> {
        let name = random_hex(8).ok_or(GrabError::Unknown)?;
        let file = Removed(self.scratch.join(format!("{name}.{ending}")));
        fs::create_dir_all(&self.scratch)
            .and_then(|()| fs::write(&file.0, contents))
            .map_err(|_| GrabError::CannotWrite)?;
        Ok(file)
    }

    fn command(&self, temporary: &Path, cookies: Option<&Path>) -> Command {
        let mut runtime = OsString::from("deno:");
        runtime.push(&self.deno);
        let mut command = process::command(&self.ytdlp);
        command.args(&self.first).args(ALWAYS);
        match cookies {
            Some(file) => command.arg("--cookies").arg(file),
            None => command.arg("--no-cookies"),
        };
        command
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
        sign_in: Option<&SignIn>,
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
        // Goes with this run's folder. yt-dlp writes the file again when it
        // ends; that is never read.
        let cookies = match sign_in {
            Some(sign_in) => {
                let file = temporary.0.join("cookies.txt");
                fs::write(&file, cookie_file(sign_in)).map_err(|_| GrabError::CannotWrite)?;
                Some(file)
            }
            None => None,
        };
        let mut command = self.command(&temporary.0, cookies.as_deref());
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

/// The Netscape format yt-dlp asks for, with its header line and Windows line
/// ends: https://github.com/yt-dlp/yt-dlp/wiki/FAQ#how-do-i-pass-cookies-to-yt-dlp
/// The fields are those of its reader, `yt_dlp/cookies.py`, where an expiry of
/// 0 is a cookie of the session.
fn cookie_file(sign_in: &SignIn) -> String {
    let flag = |set: bool| if set { "TRUE" } else { "FALSE" };
    let mut text = String::from("# Netscape HTTP Cookie File\r\n");
    for cookie in sign_in.cookies() {
        let fields = [
            cookie.domain.as_str(),
            flag(cookie.domain.starts_with('.')),
            &cookie.path,
            flag(cookie.secure),
            &cookie.expires.unwrap_or(0).to_string(),
            &cookie.name,
            &cookie.value,
        ];
        text.push_str(&fields.join("\t"));
        text.push_str("\r\n");
    }
    text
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
        // A video that does not exist, seen with yt-dlp 2026.12.12.
        "video is unavailable",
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
                "ERROR: [youtube] aaaaaaaaaaa: This video is unavailable",
                GrabError::VideoGone,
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
