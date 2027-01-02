// @vitest-environment jsdom
// One test for every state in the approved mockup.

import { screen, within } from "@testing-library/react";
import { describe, expect, test } from "vitest";
import { bar, button, noButton, rows, show, text } from "./testing";

const dialog = () => screen.getByRole("dialog");
const alert = () => screen.getByRole("alertdialog");
const link = () => screen.getByRole("textbox", { name: "Link" });

async function addWith(url: string) {
  const view = show("together");
  await view.user.click(bar());
  await view.user.paste(url);
  await view.user.keyboard("{Enter}");
  return view;
}

describe("main window", () => {
  test("empty", () => {
    show("empty");
    expect(text()).toContain("Nothing here yet");
    expect(bar()).toBe(document.activeElement);
  });

  test("running", () => {
    show("running");
    expect(text()).toContain("4 downloading \u00b7 2 waiting \u00b7 28.5 MB/s");
    expect(text()).toContain("1.8 GB of 4.8 GB");
    expect(text()).toContain("84.2 MB so far, size unknown");
    expect(noButton("Pause: survey-photos-2026.zip")).toBe(false);
    expect(noButton("Pause: field-recordings.iso")).toBe(true);
    expect(screen.getAllByRole("progressbar")).toHaveLength(6);
  });

  test("paused", () => {
    show("paused");
    expect(text()).toContain("2 paused");
    expect(text()).toContain("Grab was closed before this finished");
    expect(screen.getAllByRole("button", { name: /^Resume/ })).toHaveLength(2);
  });

  test("failed", () => {
    show("failed");
    expect(text()).toContain("Did not finish");
    expect(text()).toContain("5 did not finish");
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

  test("finished, and a program is never offered to open", () => {
    show("finished");
    expect(text()).toMatch(/Today, .*Yesterday, /);
    expect(
      screen.getAllByRole("button", { name: /^Show in folder/ }),
    ).toHaveLength(3);
    expect(noButton("Open: annual-report-2026.pdf")).toBe(false);
    expect(noButton("Open: atlas-setup-4.2.1.exe")).toBe(true);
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
    await user.click(button("Open: annual-report-2026.pdf"));
    expect(text()).toContain(
      "annual-report-2026.pdf is no longer in its folder. It may have been moved or deleted.",
    );
    expect(button("Dismiss")).toBeDefined();
  });

  test("loading", () => {
    show("loading");
    expect(text()).toContain("Loading your downloads...");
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
    expect(text()).toContain(
      "1 downloading \u00b7 1 paused \u00b7 1 did not finish \u00b7 1 waiting \u00b7 18.4 MB/s",
    );
    expect(
      screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent),
    ).toEqual(["Downloading", "Queued", "Finished"]);
  });
});

describe("dialogs", () => {
  test("Add with an empty box opens nothing", async () => {
    const { user } = show("together");
    await user.click(button("Add"));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(bar()).toBe(document.activeElement);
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
    expect(text()).toContain("2 waiting");
    expect(bar().value).toBe("");
  });

  test("bad link", async () => {
    await addWith("https://files.example.org/old/survey.zip");
    expect(dialog().textContent).toContain(
      "There is no file at this link. Check the address and try again.",
    );
    expect(link().getAttribute("aria-invalid")).toBe("true");
    expect(button("Try again")).toHaveProperty("disabled", false);
  });

  test("cannot resume", async () => {
    await addWith("https://mirror.example.net/field-recordings.iso");
    expect(dialog().textContent).toContain(
      "This server does not support pausing.",
    );
  });

  test("same name", async () => {
    await addWith("https://docs.example.org/annual-report-2026.pdf");
    expect(dialog().textContent).toContain("annual-report-2026 (1).pdf");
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

// jsdom draws nothing, so this holds the classes that BUG-0011 was missing.
test("progress parts keep their colours in high contrast", () => {
  show("together");
  const parts = [...document.querySelectorAll("[data-arrived]")];
  expect(parts.length).toBeGreaterThan(0);
  for (const part of parts)
    expect(part.className).toContain(
      part.getAttribute("data-arrived") === "true"
        ? "forced-colors:bg-[CanvasText]"
        : "forced-colors:bg-[Canvas]",
    );
});

describe("rename", () => {
  const field = () =>
    screen.getByRole("textbox", { name: "New name" }) as HTMLInputElement;

  async function renaming(to: string) {
    const view = show("finished");
    await view.user.click(button("Rename: annual-report-2026.pdf"));
    await view.user.keyboard(to);
    return view;
  }

  test("changes the name and keeps the ending", async () => {
    const { user } = await renaming("Holiday");
    expect(field().value).toBe("Holiday");
    expect(dialog().textContent).toContain(".pdf");
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(text()).toContain("Holiday.pdf");
  });

  test.each([
    ["taken", "There is already a file with this name in the folder."],
    ["a:b", "Windows does not allow this name."],
  ])("%s is refused until the name changes", async (name, reason) => {
    const { user } = await renaming(`${name}{Enter}`);
    expect(screen.getByRole("alert").textContent).toContain(reason);
    expect(button("Rename")).toHaveProperty("disabled", true);
    await user.type(field(), "x");
    expect(button("Rename")).toHaveProperty("disabled", false);
  });
});

describe("a copied link", () => {
  const LINK = "https://example.com/a.zip";

  test("fills the box, says so, and looks nothing up", async () => {
    let checks = 0;
    const { user, send } = show("empty", {
      checkLink: () => {
        checks++;
        return new Promise(() => {});
      },
    });
    send({ type: "copiedLink", link: LINK });
    expect(bar().value).toBe(LINK);
    expect(text()).toContain("From your clipboard");
    expect(checks).toBe(0);
    await user.keyboard("{Enter}");
    expect(checks).toBe(1);
  });

  test("never replaces what was typed", async () => {
    const { user, send } = show("empty");
    await user.keyboard("https://example.com/mine");
    send({ type: "copiedLink", link: LINK });
    expect(bar().value).toBe("https://example.com/mine");
    await user.click(button("Clear the link"));
    expect(bar().value).toBe("");
    send({ type: "copiedLink", link: LINK });
    expect(bar().value).toBe(LINK);
  });
});
