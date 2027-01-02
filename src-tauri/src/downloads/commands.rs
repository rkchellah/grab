//! The commands in the contract. Each one only passes the request on.

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;

use super::model::{Cleared, LinkCheck, Update};
use super::{Choice, Core, GrabError};

/// Reads the clipboard's text, for a link to fill in. Called only while the
/// window is in front. No text, a picture, or a clipboard another program is
/// holding are all normal, and say nothing.
pub fn look_at_clipboard(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // A window can come to the front before start-up has made the core.
        let Some(core) = app.try_state::<Core>() else {
            return;
        };
        if let Ok(text) = app.clipboard().read_text() {
            core.copied(text).await;
        }
    });
}

#[tauri::command]
pub async fn watch_downloads(
    window: WebviewWindow,
    core: State<'_, Core>,
    on_update: Channel<Update>,
) -> Result<(), GrabError> {
    core.watch(Box::new(move |update| {
        // A screen that has gone away is replaced by its next watch.
        let _ = on_update.send(update);
    }))
    .await?;
    // It may have come to the front before the screens were listening.
    if window.is_focused().unwrap_or(false) {
        look_at_clipboard(window.app_handle());
    }
    Ok(())
}

#[tauri::command]
pub async fn get_save_folder(core: State<'_, Core>) -> Result<String, GrabError> {
    Ok(core.save_folder().await?.display().to_string())
}

/// `None` if the user cancels.
#[tauri::command]
pub async fn choose_save_folder(
    app: AppHandle,
    window: WebviewWindow,
    core: State<'_, Core>,
) -> Result<Option<String>, GrabError> {
    let current = core.save_folder().await?;
    // Blocking is allowed here: async commands do not run on the main thread.
    let picked = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_directory(current)
        .blocking_pick_folder();
    let Some(picked) = picked else {
        return Ok(None);
    };
    let folder = picked.into_path().map_err(|_| GrabError::CannotWrite)?;
    core.set_save_folder(folder.clone()).await?;
    Ok(Some(folder.display().to_string()))
}

#[tauri::command]
pub async fn check_link(
    core: State<'_, Core>,
    link: String,
    from_chrome: Option<bool>,
) -> Result<LinkCheck, GrabError> {
    core.check_link(link, from_chrome.unwrap_or(false)).await
}

#[tauri::command]
pub async fn add_download(
    core: State<'_, Core>,
    check_id: String,
    choice: Option<Choice>,
) -> Result<(), GrabError> {
    core.add(check_id, choice).await
}

#[tauri::command]
pub async fn pause_download(core: State<'_, Core>, id: String) -> Result<(), GrabError> {
    core.pause(id).await
}

#[tauri::command]
pub async fn resume_download(core: State<'_, Core>, id: String) -> Result<(), GrabError> {
    core.resume(id).await
}

#[tauri::command]
pub async fn remove_download(core: State<'_, Core>, id: String) -> Result<(), GrabError> {
    core.remove(id).await
}

#[tauri::command]
pub async fn clear_queue(core: State<'_, Core>) -> Result<Cleared, GrabError> {
    core.clear_queue().await
}

#[tauri::command]
pub async fn undo_clear_queue(core: State<'_, Core>) -> Result<(), GrabError> {
    core.undo_clear_queue().await
}

#[tauri::command]
pub async fn clear_finished(core: State<'_, Core>) -> Result<(), GrabError> {
    core.clear_finished().await
}

#[tauri::command]
pub async fn show_in_folder(core: State<'_, Core>, id: String) -> Result<(), GrabError> {
    let file = core.file_to_show(id).await?;
    tauri_plugin_opener::reveal_item_in_dir(file).map_err(|_| GrabError::Unknown)
}

/// Only when the user presses Open, and only the kinds `name::can_open` allows.
#[tauri::command]
pub async fn open_download(core: State<'_, Core>, id: String) -> Result<(), GrabError> {
    let file = core.file_to_open(id).await?;
    tauri_plugin_opener::open_path(file, None::<&str>).map_err(|_| GrabError::Unknown)
}

#[tauri::command]
pub async fn rename_download(
    core: State<'_, Core>,
    id: String,
    name: String,
) -> Result<(), GrabError> {
    core.rename(id, name).await
}

#[tauri::command]
pub fn close_app(app: AppHandle) {
    app.exit(0);
}
