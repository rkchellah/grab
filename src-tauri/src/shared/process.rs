//! How Grab starts the programs it comes with.

use std::path::Path;
use std::process::Stdio;

use tokio::process::Command;

/// No console window for the program or for anything it starts.
/// https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PROXY_VARIABLES: [&str; 5] = [
    "http_proxy",
    "https_proxy",
    "ftp_proxy",
    "all_proxy",
    "no_proxy",
];

/// A hidden program that reads nothing, dies with its handle, and uses no proxy,
/// as Grab's own requests use none.
pub fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true);
    for variable in PROXY_VARIABLES {
        // Windows ignores the case of variable names.
        command.env_remove(variable);
    }
    command
}
