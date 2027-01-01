//! The shapes in the contract with the screens (docs/ARCHITECTURE.md).

use serde::Serialize;

use super::GrabError;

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
    pub state: DownloadState,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DownloadState {
    Queued,
    Running { bytes_per_second: u64 },
    Paused { reason: PauseReason },
    Failed { error: GrabError },
    Finished { finished_at: u64 },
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
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Update {
    List { downloads: Vec<Download> },
    Progress { items: Vec<Progress> },
    CloseBlocked { downloads: Vec<AtRisk> },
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
