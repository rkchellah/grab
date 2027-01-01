// @vitest-environment jsdom
// One test for every state in the approved mockup.

import { screen, within } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { button, noButton, rows, show, text } from "./testing";

const heading = () => screen.getByRole("heading", { level: 1 }).textContent;
const dialog = () => screen.getByRole("dialog");
const alert = () => screen.getByRole("alertdialog");
const link = () => screen.getByRole("textbox", { name: "Link" });

async function addWith(url: string) {
  const view = show("together");
  await view.user.click(button("Add download"));
  await view.user.click(link());
  await view.user.paste(url);
  return view;
}

describe("main window", () => {
  test("empty", () => {
    show("empty");
    expect(text()).toContain("No downloads yet");
    expect(screen.queryByRole("heading", { level: 1 })).toBeNull();
    expect(button("Add download")).toBeDefined();
  });

  test("running", () => {
    show("running");
    expect(heading()).toBe("4 downloading");
    expect(text()).toContain("28.5 MB/s in total, 2 queued");
    expect(text()).toContain("1.8 GB of 4.8 GB");
    expect(text()).toContain("84.2 MB so far, total size unknown");
    expect(noButton("Pause: survey-photos-2026.zip")).toBe(false);
    expect(noButton("Pause: field-recordings.iso")).toBe(true);
    expect(screen.getAllByRole("progressbar")).toHaveLength(3);
  });

  test("paused", () => {
    show("paused");
    expect(heading()).toBe("2 paused");
    expect(text()).toContain("Grab was closed before this finished");
    expect(screen.getAllByRole("button", { name: /^Resume/ })).toHaveLength(2);
  });

  test("failed", () => {
    show("failed");
    expect(heading()).toBe("5 failed");
    for (const reason of [
      "The file is no longer at this link.",
      "The connection was lost. Check your internet connection, then retry. The part you have is kept.",
      "Drive C: is full. Free at least 2.3 GB, then retry. The part you have is kept.",
      "The connection was lost. This server cannot resume, so Retry starts again from zero.",
      "The website refused access.",
    ])
      expect(text()).toContain(reason);
    expect(screen.getAllByRole("button", { name: /^Remove/ })).toHaveLength(5);
    expect(noButton(/^Cancel/)).toBe(true);
  });

  test("finished", () => {
    show("finished");
    expect(heading()).toBe("All finished");
    expect(text()).toMatch(/Today, .*Yesterday, /);
    expect(
      screen.getAllByRole("button", { name: /^Show in folder/ }),
    ).toHaveLength(3);
  });

  test("queue cleared", async () => {
    const { user } = show("running");
    await user.click(button("Clear queue"));
    expect(text()).toContain("2 queued downloads removed");
    expect(rows()).toHaveLength(4);
    expect(button("Undo")).toBe(document.activeElement);
  });

  test("undo too late", async () => {
    const { user } = show("late");
    await user.click(button("Clear queue"));
    await user.click(button("Undo"));
    expect(text()).toContain(
      "Too late to undo. The queued downloads have been removed.",
    );
    expect(noButton("Undo")).toBe(true);
    await user.click(button("Dismiss"));
    expect(text()).not.toContain("Too late");
  });

  test("action failed", async () => {
    const { user } = show("finished");
    await user.click(button("Show in folder: annual-report-2026.pdf"));
    expect(text()).toContain(
      "annual-report-2026.pdf is no longer in its folder. It may have been moved or deleted.",
    );
    expect(button("Dismiss")).toBeDefined();
  });

  test("loading", () => {
    show("loading");
    expect(text()).toBe("Loading your downloads...");
    expect(noButton("Add download")).toBe(true);
  });

  test("cannot load, then try again", async () => {
    const working = show("empty").backend.watchDownloads;
    document.body.replaceChildren();
    let tries = 0;
    const { user } = show("loaderror", {
      watchDownloads: (onUpdate) =>
        tries++ ? working(onUpdate) : Promise.reject({ kind: "engine" }),
    });
    expect(
      await screen.findByText("Grab could not load your downloads"),
    ).toBeDefined();
    await user.click(button("Try again"));
    expect(tries).toBe(2);
    expect(text()).not.toContain("could not load");
  });

  test("all together", () => {
    show("together");
    expect(heading()).toBe("1 downloading");
    expect(text()).toContain(
      "18.4 MB/s in total, 1 paused, 1 failed, 1 queued",
    );
    expect(
      screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent),
    ).toEqual(["Unfinished", "Queued", "Finished"]);
  });
});

describe("dialogs", () => {
  test("add: blank", async () => {
    const { user } = show("together");
    await user.click(button("Add download"));
    expect(link()).toBe(document.activeElement);
    expect(button("Download")).toHaveProperty("disabled", true);
    expect(dialog().textContent).toContain("C:\\Users\\You\\Downloads");
  });

  test("checking", async () => {
    await addWith("https://files.example.org/slow.zip");
    expect(dialog().textContent).toContain("Checking the link...");
    expect(button("Download")).toHaveProperty("disabled", true);
  });

  test("ready, then download", async () => {
    const { user } = await addWith("https://files.example.org/survey.zip");
    expect(dialog().textContent).toContain("4.8 GB from files.example.org");
    await user.click(button("Download"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(text()).toContain("2 queued");
  });

  test("bad link", async () => {
    await addWith("https://files.example.org/old/survey.zip");
    expect(dialog().textContent).toContain(
      "There is no file at this link. Check the address and try again.",
    );
    expect(link().getAttribute("aria-invalid")).toBe("true");
    expect(button("Check again")).toHaveProperty("disabled", false);
  });

  test("cannot resume", async () => {
    await addWith("https://mirror.example.net/field-recordings.iso");
    expect(dialog().textContent).toContain(
      "This server does not support pausing.",
    );
  });

  test("same name", async () => {
    await addWith("https://docs.example.org/annual-report-2026.pdf");
    expect(dialog().textContent).toContain("annual-report-2026.1.pdf");
    expect(dialog().textContent).toContain(
      "You already have annual-report-2026.pdf in this folder",
    );
  });

  test("cancel a download", async () => {
    const { user } = show("together");
    await user.click(button("Cancel: survey-photos-2026.zip"));
    expect(alert().textContent).toContain("Cancel this download?");
    expect(alert().textContent).toContain(
      "The 1.8 GB already downloaded of survey-photos-2026.zip will be deleted.",
    );
    await user.click(button("Keep it"));
    expect(rows()).toHaveLength(5);
    await user.click(button("Cancel: survey-photos-2026.zip"));
    await user.click(button("Cancel download"));
    expect(rows()).toHaveLength(4);
  });

  test("a download with nothing saved goes without asking", async () => {
    const { user } = show("together");
    await user.click(button("Cancel: annual-report-2026.pdf"));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(rows()).toHaveLength(4);
  });

  test("remove a failed one", async () => {
    const { user } = show("failed");
    await user.click(button("Remove: survey-photos-2026.zip"));
    expect(alert().textContent).toContain("Remove this download?");
    await user.click(button("Remove download"));
    expect(rows()).toHaveLength(4);
  });

  test("close Grab", async () => {
    let closed = 0;
    const { user } = show("quit", {
      closeApp: async () => {
        closed++;
      },
    });
    expect(alert().textContent).toContain("Close Grab and lose progress?");
    const listed = within(alert())
      .getAllByRole("listitem")
      .map((li) => li.textContent);
    expect(listed).toEqual([
      "field-recordings.iso360 MB so far",
      "export-latest.csv84.2 MB so far",
    ]);
    expect(button("Keep Grab open")).toBe(document.activeElement);
    await user.click(button("Close anyway"));
    expect(closed).toBe(1);
  });
});
