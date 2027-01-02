//! A short message from Windows when a download ends while Grab is not in
//! front. What clicking it does is Windows' own; Grab listens for nothing.

use std::time::Duration;

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::time::sleep;

/// Downloads that end this soon after one another share a message.
const GATHER: Duration = Duration::from_secs(2);
/// And no second message follows sooner than this.
const QUIET: Duration = Duration::from_secs(15);

pub struct Ending {
    pub name: String,
    pub failed: bool,
}

/// Where to send the endings. `None` in a copy that is not installed: Windows
/// knows an app by the shortcut its installer makes, and the add-on would
/// otherwise send under PowerShell's name from a build folder
/// (`src/desktop.rs` of tauri-plugin-notification 2.8.1).
pub fn start(app: AppHandle) -> Option<UnboundedSender<Ending>> {
    if !installed() {
        return None;
    }
    let (send, mut endings) = mpsc::unbounded_channel();
    // A task of its own, since asking whether the window is in front waits for
    // the main thread, which the downloads must never do.
    tauri::async_runtime::spawn(async move {
        while let Some(first) = endings.recv().await {
            sleep(GATHER).await;
            let mut batch = vec![first];
            while let Ok(next) = endings.try_recv() {
                batch.push(next);
            }
            if in_front(&app) {
                continue;
            }
            let (title, body) = message(&batch);
            // The text goes into Windows' message as text, not as markup:
            // tauri-winrt-notification 0.8.1 sets it with `SetInnerText`.
            let shown = app.notification().builder().title(title).body(body).show();
            if let Err(error) = shown {
                eprintln!("could not say that a download ended: {error}");
            }
            sleep(QUIET).await;
        }
    });
    Some(send)
}

/// The installer leaves its uninstaller beside the program; no other copy of
/// Grab has one.
fn installed() -> bool {
    std::env::current_exe().is_ok_and(|path| path.with_file_name("uninstall.exe").is_file())
}

fn in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|window| window.is_focused().unwrap_or(false))
}

/// The title and the line under it. Names only, never a link.
fn message(endings: &[Ending]) -> (String, String) {
    let failed = endings.iter().filter(|ending| ending.failed).count();
    let finished = endings.len() - failed;
    let downloads = |count| match count {
        1 => "1 download".to_string(),
        _ => format!("{count} downloads"),
    };
    let title = match (finished, failed) {
        (1, 0) => "Download finished".to_string(),
        (0, 1) => "Download failed".to_string(),
        (_, 0) => format!("{} finished", downloads(finished)),
        (0, _) => format!("{} failed", downloads(failed)),
        _ => format!("{} finished, {failed} failed", downloads(finished)),
    };
    let body = match endings {
        [] => String::new(),
        [only] => only.name.clone(),
        [first, rest @ ..] => format!("{} and {} more", first.name, rest.len()),
    };
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::{Ending, message};

    fn ending(name: &str, failed: bool) -> Ending {
        Ending {
            name: name.into(),
            failed,
        }
    }

    #[test]
    fn one_message_says_what_ended() {
        let said = |endings: &[Ending]| {
            let (title, body) = message(endings);
            format!("{title} | {body}")
        };
        let good = || ending("a.zip", false);
        let bad = || ending("b.mp4", true);

        assert_eq!(said(&[good()]), "Download finished | a.zip");
        assert_eq!(said(&[bad()]), "Download failed | b.mp4");
        assert_eq!(
            said(&[good(), good()]),
            "2 downloads finished | a.zip and 1 more"
        );
        assert_eq!(
            said(&[bad(), bad(), bad()]),
            "3 downloads failed | b.mp4 and 2 more"
        );
        assert_eq!(
            said(&[good(), bad()]),
            "1 download finished, 1 failed | a.zip and 1 more"
        );
    }
}
