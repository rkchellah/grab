use serde::{Deserialize, Serialize};

/// What went wrong, as the screens receive it. They choose the words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GrabError {
    InvalidLink,
    NotFound,
    AccessDenied,
    Network,
    Server,
    DiskFull {
        drive: String,
        needed_bytes: Option<u64>,
    },
    CannotWrite,
    FileChanged,
    FileMissing,
    Engine,
    OutOfDate,
    Unknown,
}
