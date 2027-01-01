import { beforeEach, describe, expect, it, vi } from "vitest";
import { createTauriBackend } from "./commands";

const sent: { command: string; args: unknown }[] = [];
let answer: () => Promise<unknown>;

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    constructor(public onmessage: unknown) {}
  },
  invoke: (command: string, args?: unknown) => {
    sent.push({ command, args });
    return answer();
  },
}));

beforeEach(() => {
  sent.length = 0;
  answer = () => Promise.resolve();
});

// The names and arguments in commands.rs, as Tauri expects them.
describe("the real backend", () => {
  it("calls each command with its arguments", async () => {
    const backend = createTauriBackend();
    await backend.getSaveFolder();
    await backend.chooseSaveFolder();
    await backend.checkLink("http://example.com/a");
    await backend.addDownload("c1", "sound");
    await backend.pauseDownload("d1");
    await backend.resumeDownload("d2");
    await backend.removeDownload("d3");
    await backend.clearQueue();
    await backend.undoClearQueue();
    await backend.clearFinished();
    await backend.showInFolder("d4");
    await backend.openDownload("d5");
    await backend.renameDownload("d6", "Holiday");
    await backend.closeApp();

    expect(sent.map((s) => [s.command, s.args])).toEqual([
      ["get_save_folder", undefined],
      ["choose_save_folder", undefined],
      ["check_link", { link: "http://example.com/a" }],
      ["add_download", { checkId: "c1", choice: "sound" }],
      ["pause_download", { id: "d1" }],
      ["resume_download", { id: "d2" }],
      ["remove_download", { id: "d3" }],
      ["clear_queue", undefined],
      ["undo_clear_queue", undefined],
      ["clear_finished", undefined],
      ["show_in_folder", { id: "d4" }],
      ["open_download", { id: "d5" }],
      ["rename_download", { id: "d6", name: "Holiday" }],
      ["close_app", undefined],
    ]);
  });

  it("watches through a channel, and one watch at a time", async () => {
    const backend = createTauriBackend();
    let refuse = (_: unknown) => {};
    answer = () =>
      new Promise((_, reject) => {
        refuse = reject;
      });
    const onUpdate = () => {};

    const first = backend.watchDownloads(onUpdate);
    const second = backend.watchDownloads(onUpdate);
    await Promise.resolve();
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      command: "watch_downloads",
      args: { onUpdate: { onmessage: onUpdate } },
    });

    answer = () => Promise.resolve();
    refuse({ kind: "unknown" });
    await expect(first).rejects.toEqual({ kind: "unknown" });
    await second;
    expect(sent).toHaveLength(2);
  });
});
