// The real backend: the commands in src-tauri/src/downloads/commands.rs.
// Tauri turns the camelCase names sent here into Rust's snake_case.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Backend, Update } from "./contract";

export function createTauriBackend(): Backend {
  // Rust sends to the channel of the last watch it handled, so each watch must
  // be answered before the next one is sent.
  let watching: Promise<void> = Promise.resolve();

  return {
    watchDownloads(onUpdate) {
      const watch = () =>
        invoke<void>("watch_downloads", {
          onUpdate: new Channel<Update>(onUpdate),
        });
      watching = watching.then(watch, watch);
      return watching;
    },
    getSaveFolder: () => invoke("get_save_folder"),
    chooseSaveFolder: () => invoke("choose_save_folder"),
    checkLink: (link, fromChrome) => invoke("check_link", { link, fromChrome }),
    addDownload: (checkId, choice) =>
      invoke("add_download", { checkId, choice }),
    pauseDownload: (id) => invoke("pause_download", { id }),
    resumeDownload: (id) => invoke("resume_download", { id }),
    removeDownload: (id) => invoke("remove_download", { id }),
    clearQueue: () => invoke("clear_queue"),
    undoClearQueue: () => invoke("undo_clear_queue"),
    clearFinished: () => invoke("clear_finished"),
    showInFolder: (id) => invoke("show_in_folder", { id }),
    openDownload: (id) => invoke("open_download", { id }),
    renameDownload: (id, name) => invoke("rename_download", { id, name }),
    closeApp: () => invoke("close_app"),
  };
}
