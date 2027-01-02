// Stops a console window opening beside the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> tauri::Result<()> {
    if grab_lib::run_as_chrome_host() {
        return Ok(());
    }
    grab_lib::run()
}
