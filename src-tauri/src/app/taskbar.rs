//! Grab's button on the taskbar, which is seen when its window is not.

use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{UserAttentionType, WebviewWindow};

use crate::downloads::{News, Overall};

/// Never brings the window forward or takes the keyboard.
pub fn show(window: &WebviewWindow, news: &News) {
    let done = match *news {
        News::Overall(overall) => {
            let (status, progress) = match overall {
                Overall::Idle => (ProgressBarStatus::None, None),
                // Moves without filling up.
                Overall::Unknown => (ProgressBarStatus::Indeterminate, None),
                Overall::Percent(percent) => (ProgressBarStatus::Normal, Some(percent.into())),
            };
            window.set_progress_bar(ProgressBarState {
                status: Some(status),
                progress,
            })
        }
        // The calm kind: on Windows the button flashes a few times, and the
        // other kind until the window is opened. Nothing when it is in front
        // (`request_user_attention` in tao's platform_impl/windows/window.rs,
        // which calls FlashWindowEx).
        News::Ended { .. } => window.request_user_attention(Some(UserAttentionType::Informational)),
    };
    if let Err(error) = done {
        eprintln!("could not change the taskbar button: {error}");
    }
}
