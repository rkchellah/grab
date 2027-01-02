// Shared by the screen tests. Import it first.
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach } from "vitest";
import type { Backend, Download, Update } from "./contract";
import { DownloadsScreen } from "./DownloadsScreen";
import { createFakeBackend, type FakeBackend } from "./fake";

afterEach(cleanup);

export function show(scene: string, change: Partial<Backend> = {}) {
  const fake = createFakeBackend(scene);
  // The list the screen was last given, so a test can send a changed copy back.
  let list: Download[] = [];
  const backend: FakeBackend = {
    ...fake,
    watchDownloads: (onUpdate) =>
      fake.watchDownloads((update) => {
        if (update.type === "list") list = update.downloads;
        onUpdate(update);
      }),
    ...change,
  };
  const user = userEvent.setup();
  render(<DownloadsScreen backend={backend} />);
  return {
    backend,
    list: () => list,
    user,
    send: (update: Update) => act(() => backend.send(update)),
  };
}

export const button = (name: string | RegExp) =>
  screen.getByRole("button", { name });
export const noButton = (name: string | RegExp) =>
  screen.queryByRole("button", { name }) === null;
export const rows = () => screen.queryAllByRole("listitem");
export const text = () => document.body.textContent ?? "";

/** The box at the top. */
export const bar = () =>
  screen.getByRole("textbox", { name: "Link to download" }) as HTMLInputElement;
