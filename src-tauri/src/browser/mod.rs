//! The Chrome extension's way into Grab. Chrome starts `grab.exe` as a native
//! messaging host (`host`), which passes each message over a named pipe to the
//! Grab that is open (`server`).

mod host;
mod protocol;
mod register;
mod server;
#[cfg(test)]
mod tests;
mod windows;

use std::io;
use std::path::PathBuf;

use tauri::State;

use crate::downloads::{Core, GrabError};
use register::{Registration, Status};
use server::Server;

/// The id that follows from the public "key" in the extension's manifest.
const ORIGIN: &str = "chrome-extension://cjfboocnbabdlajkigkldhomghmmngmn/";

fn pipe_name(identifier: &str) -> io::Result<String> {
    Ok(format!(r"\\.\pipe\{identifier}.{}", windows::sign_in()?))
}

/// If Chrome started this program, does that work and returns true.
/// `identifier` is Grab's, which also names the host.
pub fn run_host(identifier: &str) -> bool {
    let Some(origin) = std::env::args().nth(1) else {
        return false;
    };
    if !origin.starts_with("chrome-extension://") {
        return false;
    }
    host::run(&origin, identifier);
    true
}

/// What the commands need.
pub struct Bridge(Registration);

/// The extension as Grab ships it, beside the program, for Chrome to load.
fn shipped_extension() -> io::Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("extension"))
}

/// Starts listening for the host. `data` is Grab's data folder, and `show`
/// brings its window to the front.
pub fn start(
    core: Core,
    data: PathBuf,
    identifier: &str,
    show: impl Fn() + Send + Sync + 'static,
) -> io::Result<Bridge> {
    let registration = || -> io::Result<Registration> {
        Ok(Registration {
            hosts: register::CHROME_HOSTS.to_string(),
            host: identifier.to_string(),
            folder: data.clone(),
            program: std::env::current_exe()?,
        })
    };
    if let Err(error) = registration()?.follow_program() {
        eprintln!("could not point Chrome at this copy of Grab: {error}");
    }
    let server = Server {
        core,
        registration: registration()?,
        show: Box::new(show),
    };
    let name = identifier.to_string();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = server::serve(server, &name).await {
            eprintln!("Chrome cannot reach Grab: {error}");
        }
    });
    Ok(Bridge(registration()?))
}

#[tauri::command]
pub fn chrome_status(bridge: State<'_, Bridge>) -> Status {
    bridge.0.status()
}

#[tauri::command]
pub async fn connect_chrome(bridge: State<'_, Bridge>) -> Result<(), GrabError> {
    bridge.0.connect().map_err(|_| GrabError::Unknown)
}

#[tauri::command]
pub async fn disconnect_chrome(bridge: State<'_, Bridge>) -> Result<(), GrabError> {
    bridge.0.disconnect().map_err(|_| GrabError::Unknown)
}

#[tauri::command]
pub fn extension_folder() -> Result<String, GrabError> {
    let folder = shipped_extension().map_err(|_| GrabError::Unknown)?;
    Ok(folder.display().to_string())
}

#[tauri::command]
pub fn show_extension_folder() -> Result<(), GrabError> {
    let folder = shipped_extension().map_err(|_| GrabError::Unknown)?;
    if !folder.is_dir() {
        return Err(GrabError::FileMissing);
    }
    tauri_plugin_opener::reveal_item_in_dir(folder).map_err(|_| GrabError::Unknown)
}
