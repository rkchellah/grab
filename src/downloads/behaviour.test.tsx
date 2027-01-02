// @vitest-environment jsdom
// Keyboard use, live updates and the rules in the contract.

import { act, fireEvent, screen } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import type { Download } from "./contract";
import { bar, button, noButton, rows, show, text } from "./testing";

const link = () => screen.getByRole("textbox", { name: "Link" });
const focused = () => document.activeElement?.getAttribute("aria-label");

/** Puts a link in the box at the top and presses Enter. */
async function add(user: ReturnType<typeof show>["user"], url: string) {
  await user.click(bar());
  await user.paste(url);
  await user.keyboard("{Enter}");
}

afterEach(() => vi.useRealTimers());

describe("keyboard", () => {
  test("Tab reaches the buttons in reading order", async () => {
    const { user } = show("together");
    expect(document.activeElement).toBe(bar());
    await user.tab();
    expect(document.activeElement).toBe(button("Add"));
    await user.tab();
    // The newest download is on top.
    const newest = "regional-transport-model-input";
    expect(focused()).toContain(`Retry: ${newest}`);
    await user.tab();
    expect(focused()).toContain(`Remove: ${newest}`);
  });

  test("closing a dialog gives the focus back", async () => {
    const { user } = show("together");
    await user.click(button("Cancel: survey-photos-2026.zip"));
    await user.click(button("Keep it"));
    expect(focused()).toBe("Cancel: survey-photos-2026.zip");
  });

  test("focus stays on the button when Pause becomes Resume", async () => {
    const { user } = show("together");
    button("Pause: survey-photos-2026.zip").focus();
    await user.keyboard("{Enter}");
    expect(focused()).toBe("Resume: survey-photos-2026.zip");
    await user.keyboard(" ");
    expect(focused()).toBe("Pause: survey-photos-2026.zip");
  });

  test("a typed link is checked with Enter, and Enter again downloads", async () => {
    const { user } = show("empty");
    await user.keyboard("https://files.example.org/a.zip{Enter}");
    expect(text()).toContain("4.8 GB from files.example.org");
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(rows()).toHaveLength(1);
  });

  test("a link fixed in the dialog is checked on leaving the field", async () => {
    const { user } = show("empty");
    await user.keyboard("ftp://files.example.org/a.zip{Enter}");
    expect(text()).toContain("It has to start with http:// or https://.");
    await user.clear(link());
    await user.type(link(), "https://files.example.org/a.zip");
    await user.tab();
    expect(text()).toContain("4.8 GB from files.example.org");
  });

  test("Escape closes a dialog", async () => {
    const { user } = show("together");
    await add(user, "https://files.example.org/a.zip");
    // Escape on a modal dialog reaches the page as its cancel event.
    fireEvent(screen.getByRole("dialog"), new Event("cancel"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("add dialog", () => {
  test("ignores the reply for a link that is no longer in the box", async () => {
    const answers: ((name: string) => void)[] = [];
    const { user } = show("empty", {
      checkLink: () =>
        new Promise((resolve) =>
          answers.push((name) =>
            resolve({
              checkId: name,
              name,
              takenName: null,
              host: "example.org",
              totalBytes: null,
              canResume: true,
              video: null,
            }),
          ),
        ),
    });
    await add(user, "https://example.org/first");
    await user.clear(link());
    await user.paste("https://example.org/second");
    await act(async () => answers[1]?.("second.zip"));
    await act(async () => answers[0]?.("first.zip"));
    expect(text()).toContain("second.zip");
    expect(text()).not.toContain("first.zip");
    expect(text()).toContain("Size unknown, from example.org");
  });

  test("checks the link again when the check has expired", async () => {
    let checks = 0;
    const { user } = show("empty", {
      checkLink: async () => ({
        checkId: `c${++checks}`,
        name: "a.zip",
        takenName: null,
        host: "example.org",
        totalBytes: 1024,
        canResume: true,
        video: null,
      }),
      addDownload: () => Promise.reject({ kind: "outOfDate" }),
    });
    await add(user, "https://example.org/a.zip");
    await user.click(button("Download"));
    expect(checks).toBe(2);
    expect(screen.getByRole("dialog")).toBeDefined();
  });

  test("checks the link again after the folder changes", async () => {
    let checks = 0;
    const { user } = show("empty", {
      checkLink: () => {
        checks++;
        return Promise.reject({ kind: "network" });
      },
    });
    await add(user, "https://example.org/a.zip");
    await user.click(button("Change folder"));
    expect(text()).toContain("D:\\Downloads");
    expect(checks).toBe(2);
  });
});

describe("the link in the box", () => {
  test("is the one checked when the folder picker closes", async () => {
    let pick: (folder: string) => void = () => {};
    const checked: string[] = [];
    const { user } = show("empty", {
      checkLink: (link) => {
        checked.push(link);
        return new Promise(() => {});
      },
      chooseSaveFolder: () => new Promise((resolve) => (pick = resolve)),
    });
    await add(user, "https://example.org/old.zip");
    await user.click(button("Change folder"));
    await user.clear(link());
    await user.paste("https://example.org/new.zip");
    await act(async () => pick("D:\\Downloads"));
    expect(checked.at(-1)).toBe("https://example.org/new.zip");
  });
});

describe("updates", () => {
  test("progress moves the running rows only", () => {
    const view = show("together");
    const [photos, setup] = view.list();
    const item = (id = "") => ({
      id,
      receivedBytes: 3 * 1024 ** 3,
      totalBytes: 4 * 1024 ** 3,
      bytesPerSecond: 2 * 1024 ** 2,
      pieces: new Array<boolean>(60).fill(true),
    });
    view.send({ type: "progress", items: [item(photos?.id), item(setup?.id)] });
    expect(text().match(/3\.0 GB of 4\.0 GB/g)).toHaveLength(1);
    expect(text()).toContain("2.0 MB/s");
  });

  test("the close warning drops a download that stops, then closes", () => {
    const view = show("quit");
    const list = view.list();
    const finish = (name: string) =>
      list.map(
        (d): Download =>
          d.name === name
            ? { ...d, state: { status: "finished", finishedAt: Date.now() } }
            : d,
      );
    view.send({ type: "list", downloads: finish("export-latest.csv") });
    const warning = screen.getByRole("alertdialog");
    expect(warning.textContent).toContain("field-recordings.iso");
    expect(warning.textContent).not.toContain("export-latest.csv");
    view.send({ type: "list", downloads: [] });
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  test("Keep Grab open closes the warning, and the next attempt shows it", async () => {
    const view = show("quit");
    const [, , noResume] = view.list();
    await view.user.click(button("Keep Grab open"));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    view.send({
      type: "closeBlocked",
      downloads: [
        {
          id: noResume?.id ?? "",
          name: "field-recordings.iso",
          receivedBytes: 1,
        },
      ],
    });
    expect(screen.getByRole("alertdialog")).toBeDefined();
  });

  test("the remove question goes away if the download finishes", async () => {
    const view = show("together");
    const list = view.list();
    await view.user.click(button("Cancel: survey-photos-2026.zip"));
    view.send({
      type: "list",
      downloads: list.map(
        (d): Download => ({
          ...d,
          state: { status: "finished", finishedAt: Date.now() },
        }),
      ),
    });
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

describe("rules", () => {
  test("a failed Close anyway says so inside the warning", async () => {
    const { user } = show("quit", {
      closeApp: () => Promise.reject({ kind: "unknown" }),
    });
    await user.click(button("Close anyway"));
    const warning = screen.getByRole("alertdialog");
    expect(warning.textContent).toContain("Could not close Grab.");
    await user.click(button("Keep Grab open"));
    expect(text()).not.toContain("Could not close Grab.");
  });

  test("a running download never shows 100%", () => {
    const view = show("together");
    const [photos] = view.list();
    view.send({
      type: "progress",
      items: [
        {
          id: photos?.id ?? "",
          receivedBytes: 996,
          totalBytes: 1000,
          bytesPerSecond: 1,
          pieces: null,
        },
      ],
    });
    const row = rows().find((r) => r.textContent?.includes(photos?.name ?? ""));
    expect(
      row?.querySelector('[role="progressbar"]')?.getAttribute("aria-valuenow"),
    ).toBe("99");
  });

  test("the mockup's percentages are shown as drawn", () => {
    show("running");
    expect(
      screen
        .getAllByRole("progressbar")
        .map((bar) => bar.getAttribute("aria-valuenow")),
    ).toEqual([null, "22", "71", "37", "0", "0"]);
  });

  test("Retry starts from zero when the server cannot resume", async () => {
    const { user } = show("failed");
    await user.click(button("Retry: field-recordings.iso"));
    expect(text()).toContain("0 MB of 1.6 GB");
  });

  test("Grab reopened: a download that cannot resume says so", () => {
    const view = show("together");
    const [photos] = view.list();
    view.send({
      type: "list",
      downloads: [
        {
          ...(photos as Download),
          canResume: false,
          receivedBytes: 0,
          state: { status: "paused", reason: "appClosed" },
        },
      ],
    });
    expect(text()).toContain("Grab was closed. Starts again from zero");
  });

  test("Undo restores the rows", async () => {
    const { user } = show("running");
    await user.click(button("Clear queue"));
    await user.click(button("Undo"));
    expect(rows()).toHaveLength(6);
    expect(noButton("Undo")).toBe(true);
  });

  test("Undo lasts as long as Rust says", async () => {
    vi.useFakeTimers();
    show("running");
    await act(async () => fireEvent.click(button("Clear queue")));
    await act(() => vi.advanceTimersByTimeAsync(7999));
    expect(noButton("Undo")).toBe(false);
    await act(() => vi.advanceTimersByTimeAsync(1));
    expect(noButton("Undo")).toBe(true);
  });

  test("Clear list keeps everything else", async () => {
    const { user } = show("together");
    await user.click(button("Clear list"));
    expect(rows()).toHaveLength(4);
  });

  test("outOfDate from a row button is not shown", async () => {
    const { user } = show("together", {
      pauseDownload: () => Promise.reject({ kind: "outOfDate" }),
    });
    await user.click(button("Pause: survey-photos-2026.zip"));
    expect(noButton("Dismiss")).toBe(true);
  });

  test("a rejection that is not a GrabError still says something", async () => {
    const { user } = show("together", {
      pauseDownload: () => Promise.reject(new Error("boom")),
    });
    await user.click(button("Pause: survey-photos-2026.zip"));
    expect(text()).toContain("Could not pause survey-photos-2026.zip.");
    expect(text()).not.toContain("boom");
  });
});
