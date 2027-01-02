//! The shapes in the contract with the screens (docs/ARCHITECTURE.md).

use serde::Serialize;

use super::{Choice, Found, GrabError};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: String,
    pub name: String,
    pub host: String,
    pub total_bytes: Option<u64>,
    pub received_bytes: u64,
    pub can_resume: bool,
    pub pieces: Option<Vec<bool>>,
    /// `None` for an ordinary file.
    pub video: Option<Chosen>,
    /// A finished file that `open_download` will open.
    pub can_open: bool,
    pub state: DownloadState,
}

/// What was chosen from a video page.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Chosen {
    pub choice: Choice,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DownloadState {
    Queued,
    Running {
        bytes_per_second: u64,
    },
    Paused {
        reason: PauseReason,
    },
    Failed {
        error: GrabError,
    },
    Finished {
        finished_at: u64,
    },
    /// A video's picture and sound are being put together. Saved as running.
    Joining,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PauseReason {
    User,
    AppClosed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkCheck {
    pub check_id: String,
    pub name: String,
    pub taken_name: Option<String>,
    pub host: String,
    pub total_bytes: Option<u64>,
    pub can_resume: bool,
    pub video: Option<Found>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Update {
    List {
        downloads: Vec<Download>,
    },
    Progress {
        items: Vec<Progress>,
    },
    CloseBlocked {
        downloads: Vec<AtRisk>,
    },
    /// A link on the clipboard when the window came to the front.
    CopiedLink {
        link: String,
    },
    /// A link the extension's button or menu sent: open the add dialog with it.
    FromChrome {
        link: String,
        /// The YouTube sign-in came with it.
        signed_in: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub id: String,
    pub received_bytes: u64,
    pub total_bytes: Option<u64>,
    pub bytes_per_second: u64,
    pub pieces: Option<Vec<bool>>,
}

/// A running download that closing Grab would lose.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AtRisk {
    pub id: String,
    pub name: String,
    pub received_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cleared {
    pub removed: usize,
    pub undo_ms: u64,
}
