//! Window, navigation and start-up.

mod caption;
mod notify;
#[cfg(test)]
mod real_sites;
mod taskbar;

use tauri::{Manager, RunEvent, WindowEvent};

use crate::browser;
use crate::downloads::{Core, News, commands};
use crate::media;

/// The page is drawn at the size of the approved mockup as Chella sees it: in a
/// browser at 80%, on a screen at 125%. The window's sizes in
/// `tauri.conf.json` are this much smaller too. A zoom of the web view and not
/// of the CSS, whose narrow layout reads the width of the view. WebView2 keeps
/// a zoom set by the program across pages loaded later:
/// https://learn.microsoft.com/en-us/microsoft-edge/webview2/reference/win32/icorewebview2controller#get_zoomfactor
const ZOOM: f64 = 0.8;

/// If Chrome started Grab to pass it a message, does that instead of opening.
pub fn run_as_chrome_host() -> bool {
    browser::run_host(&context().config().identifier)
}

/// Opens the main window and returns when the app closes.
pub fn run() -> tauri::Result<()> {
    tauri::Builder::default()
        // First, as its page says: https://v2.tauri.app/plugin/single-instance/
        // Two copies of Grab would write to the same files.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _folder| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        // No capability lets the screens use it: only Rust reads the clipboard.
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        // No capability either: only Rust says that a download ended.
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let program = std::env::current_exe()?.with_file_name("aria2c.exe");
            let helpers = program.parent().ok_or("the program has no folder")?;
            let folder = app.path().download_dir()?;
            let data = app.path().app_local_data_dir()?;
            // If this fails, opening the database fails and says so.
            let _ = std::fs::create_dir_all(&data);
            let video = media::helper(helpers, &data.join("video-temp"));
            let core = Core::new(program, folder, &data.join("grab.db"), video)
                .map_err(|_| "could not start the downloads")?;
            app.manage(core.clone());
            let handle = app.handle().clone();
            let show = move || {
                if let Some(window) = handle.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            };
            let bridge = browser::start(core.clone(), data, &app.config().identifier, show)?;
            app.manage(bridge);
            if let Some(window) = app.get_webview_window("main") {
                caption::hide_text(&window);
                // Here, before the page is drawn, so that it is never large
                // first. A failure leaves it large, which still works.
                if let Err(error) = window.set_zoom(ZOOM) {
                    eprintln!("could not set the size of the page: {error}");
                }
                let messages = notify::start(app.handle().clone());
                tauri::async_runtime::spawn(async move {
                    let hear = move |news| {
                        taskbar::show(&window, &news);
                        if let (News::Ended { name, failed }, Some(messages)) = (news, &messages) {
                            let _ = messages.send(notify::Ending { name, failed });
                        }
                    };
                    // Without it the taskbar says nothing, and all else works.
                    if core.report_to(Box::new(hear)).await.is_err() {
                        eprintln!("the taskbar cannot follow the downloads");
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::watch_downloads,
            commands::get_save_folder,
            commands::choose_save_folder,
            commands::check_link,
            commands::add_download,
            commands::pause_download,
            commands::resume_download,
            commands::remove_download,
            commands::clear_queue,
            commands::undo_clear_queue,
            commands::clear_finished,
            commands::show_in_folder,
            commands::open_download,
            commands::rename_download,
            commands::close_app,
            browser::chrome_status,
            browser::connect_chrome,
            browser::disconnect_chrome,
            browser::extension_folder,
            browser::show_extension_folder,
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(true) = event {
                commands::look_at_clipboard(window.app_handle());
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                // The answer takes a moment, so hold the window until then.
                api.prevent_close();
                let app = window.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    if !app.state::<Core>().close_blocked().await {
                        app.exit(0);
                    }
                });
            }
        })
        .build(context())?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                let core = app.state::<Core>();
                tauri::async_runtime::block_on(core.shutdown());
            }
        });
    Ok(())
}

fn context() -> tauri::Context {
    tauri::generate_context!()
}

#[cfg(test)]
mod tests {
    use super::context;
    use tauri::utils::config::DisabledCspModificationKind;

    /// Compares the whole policy, so any change to it also has to be made here.
    #[test]
    fn content_security_policy_is_unchanged() {
        let context = context();
        let security = &context.config().app.security;

        assert_eq!(
            security.csp.as_ref().map(ToString::to_string).as_deref(),
            Some(concat!(
                "default-src 'none'; ",
                "script-src 'self'; ",
                "style-src 'self'; ",
                "img-src 'self'; ",
                "font-src 'self'; ",
                "connect-src ipc: http://ipc.localhost; ",
                "base-uri 'none'; ",
                "form-action 'none'; ",
                "object-src 'none'",
            )),
        );
        assert!(security.dev_csp.is_none(), "devCsp replaces csp in dev");
        assert!(
            matches!(
                security.dangerous_disable_asset_csp_modification,
                DisabledCspModificationKind::Flag(false)
            ),
            "Tauri must be able to add its script hashes to the policy"
        );
    }
}
