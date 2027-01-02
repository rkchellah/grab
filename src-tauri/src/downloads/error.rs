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
    /// A video that is private or removed.
    VideoGone,
    SignInNeeded,
    /// The site takes Grab for a robot.
    RobotCheck,
    LiveVideo,
    NoVideo,
    /// A video helper is missing, stopped or too old.
    VideoHelper,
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
    /// Another file has the name asked for.
    NameTaken,
    /// Windows does not allow the name asked for.
    NameNotAllowed,
    Engine,
    OutOfDate,
    Unknown,
}
