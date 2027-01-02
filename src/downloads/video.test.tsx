// @vitest-environment jsdom
// Videos: looking one up, choosing what to save, and its rows.

import { act, fireEvent, screen } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import type { Download, LinkCheck } from "./contract";
import { bar, button, noButton, rows, show, text } from "./testing";

const PAGE = "https://videos.example.com/watch/";
const link = () => screen.getByRole("textbox", { name: "Link" });
const radios = () => screen.queryAllByRole("radio") as HTMLInputElement[];
const choices = () =>
  radios().map((r) => r.closest("label")?.textContent ?? "");
const dialog = () => screen.getByRole("dialog");

afterEach(() => vi.useRealTimers());

async function look(path: string) {
  const screenUnderTest = show("empty");
  await screenUnderTest.user.keyboard(`${PAGE}${path}{Enter}`);
  return screenUnderTest;
}

describe("the add dialog", () => {
  test("a video: title, length, and best quality already chosen", async () => {
    await look("bread");
    expect(dialog().textContent).toContain("Baking flat bread on a clay stove");
    expect(dialog().textContent).toContain("videos.example.com \u00b7 12:34");
    expect(choices()).toEqual([
      "Best quality1080p \u00b7 240 MB",
      "Smaller file480p \u00b7 80 MB",
      "Sound only6 MB",
    ]);
    expect(radios().map((r) => r.checked)).toEqual([true, false, false]);
    expect(button("Download")).toHaveProperty("disabled", false);
  });

  test("the choice picked is the one downloaded", async () => {
    const { user, list } = await look("bread");
    await user.click(screen.getByRole("radio", { name: /Sound only/ }));
    await user.click(button("Download"));
    expect(list()[0]?.video).toEqual({ choice: "sound", height: null });
    expect(text()).toContain("videos.example.com \u00b7 sound only");
    expect(text()).toContain("Baking flat bread on a clay stove.m4a");
  });

  test("Enter on the link downloads the first choice", async () => {
    const { user, list } = await look("bread");
    await user.keyboard("{Enter}");
    expect(list()[0]?.video).toEqual({ choice: "best", height: 1080 });
    expect(text()).toContain("videos.example.com \u00b7 1080p");
  });

  test("sizes the website does not give", async () => {
    await look("unknown");
    expect(choices().every((c) => c.endsWith("Size unknown"))).toBe(true);
  });

  test("one quality only is just Video", async () => {
    await look("one");
    expect(choices()).toEqual(["Video1080p \u00b7 240 MB", "Sound only6 MB"]);
  });

  test("a very long title, shown in full on hover", async () => {
    await look("long");
    expect(dialog().textContent).toContain("the file name will be shortened");
    expect(
      screen.getByTitle(/^How we rebuilt/).textContent?.length,
    ).toBeGreaterThan(400);
  });

  test("a playlist link takes one video", async () => {
    await look("bread?list=weekend");
    expect(dialog().textContent).toContain(
      "Grab will download only this video",
    );
  });

  test.each([
    ["private", "private or has been removed"],
    ["signin", "only be watched after signing in"],
    ["robot", "thinks Grab is a robot. Wait a while, then try again later."],
    ["live", "cannot download live video"],
    ["novideo", "For a file, press the page's download button"],
    ["helper", "has stopped or is too old"],
  ])("%s: the reason sits under the link", async (path, reason) => {
    await look(path);
    expect(screen.getByRole("alert").textContent).toContain(reason);
    expect(link().getAttribute("aria-invalid")).toBe("true");
    expect(button("Try again")).toBeDefined();
  });

  test("the wait says so only when it is long, and Cancel works", async () => {
    vi.useFakeTimers();
    let answer = (_: LinkCheck) => {};
    const checkLink = vi.fn(
      () =>
        new Promise<LinkCheck>((resolve) => {
          answer = resolve;
        }),
    );
    show("empty", { checkLink });
    fireEvent.change(bar(), { target: { value: `${PAGE}bread` } });
    fireEvent.click(button("Add"));
    expect(dialog().textContent).toContain("Checking the link...");
    expect(dialog().textContent).not.toContain("video");
    act(() => vi.advanceTimersByTime(2000));
    expect(dialog().textContent).toContain("Looking for a video.");
    fireEvent.click(button("Cancel"));
    expect(screen.queryByRole("dialog")).toBeNull();
    await act(async () =>
      answer({
        checkId: "late",
        name: "late.mp4",
        takenName: null,
        host: "videos.example.com",
        totalBytes: null,
        canResume: true,
        video: null,
      }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(text()).not.toContain("late.mp4");
  });

  test("going to Cancel does not start another lookup", async () => {
    const checkLink = vi.fn(() => Promise.reject({ kind: "network" }));
    const { user } = show("empty", { checkLink });
    await user.keyboard(`${PAGE}bread{Enter}`);
    await user.type(link(), "2");
    await user.click(button("Cancel"));
    expect(checkLink).toHaveBeenCalledTimes(1);
  });

  test("a file has no choices and is added with none", async () => {
    const add = vi.fn(() => Promise.resolve());
    const { user } = show("empty", { addDownload: add });
    await user.keyboard("https://files.example.org/a.zip{Enter}");
    expect(radios()).toHaveLength(0);
    await user.click(button("Download"));
    expect(add).toHaveBeenCalledWith(expect.any(String), null);
  });
});

describe("video rows", () => {
  test("empty names videos too", () => {
    show("empty");
    expect(text()).toContain("Copy the link to a video or a file");
  });

  test("downloading, and joining picture and sound", () => {
    show("videos");
    expect(text()).toContain("4 downloading");
    const joining = rows().find((r) => r.textContent?.includes("Five knots"));
    expect(joining?.textContent).toContain("Finishing...");
    expect(joining?.textContent).toContain("Almost done");
    expect(joining?.textContent).not.toContain("%");
    expect(
      [...(joining?.querySelectorAll("button") ?? [])].map((b) =>
        b.getAttribute("aria-label"),
      ),
    ).toEqual(["Cancel: Five knots worth knowing.mp4"]);
    expect(text()).toContain("so far, size unknown");
  });

  test("progress does not undo joining", () => {
    const { list, send } = show("videos");
    const joining = list().find(
      (d) => d.state.status === "joining",
    ) as Download;
    send({
      type: "progress",
      items: [
        {
          id: joining.id,
          receivedBytes: 1,
          totalBytes: 2,
          bytesPerSecond: 3,
          pieces: null,
        },
      ],
    });
    expect(text()).toContain("Finishing...");
  });

  test("the close warning keeps a download that starts joining", () => {
    const { list, send } = show("videos");
    const first = list()[0] as Download;
    send({
      type: "closeBlocked",
      downloads: [{ id: first.id, name: first.name, receivedBytes: 1 }],
    });
    send({
      type: "list",
      downloads: list().map((d) =>
        d.id === first.id ? { ...d, state: { status: "joining" } } : d,
      ),
    });
    expect(screen.getByRole("alertdialog")).toBeDefined();
  });

  test("paused, one of them by closing Grab", () => {
    show("videopaused");
    expect(text()).toContain("videos.example.com \u00b7 1080p");
    expect(text()).toContain("Grab was closed before this finished");
    expect(screen.getAllByRole("button", { name: /^Resume/ })).toHaveLength(2);
  });

  test("failed, each with its reason", () => {
    show("videofailed");
    expect(text()).toContain("Wait a while, then retry later.");
    expect(text()).toContain("Check your internet connection, then retry.");
    const gone = rows().find((r) => r.textContent?.includes("Morning birds"));
    expect(gone?.textContent).toContain("private or has been removed.");
    // It cannot resume, but that is beside the point for a removed video.
    expect(gone?.textContent).not.toContain("starts again from zero");
  });

  test("finished", () => {
    show("videofinished");
    expect(text()).toContain("sound only");
    expect(noButton(/^Pause/)).toBe(true);
    expect(screen.getAllByRole("button", { name: /^Show/ })).toHaveLength(2);
  });
});
