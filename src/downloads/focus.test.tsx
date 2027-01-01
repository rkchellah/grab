// @vitest-environment jsdom

import { act, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Download, Update } from "./contract";
import { button, rows, show } from "./testing";

const row = (name: string) =>
  rows().find((r) => r.textContent?.includes(name)) as HTMLElement;

describe("the keyboard when a row goes or changes group", () => {
  it("moves to the next row, and not to its Cancel button", async () => {
    const { user, list } = show("running");
    const [first, second] = list().filter((d) => d.state.status === "queued");
    const cancel = button(`Cancel: ${first?.name}`);
    cancel.focus();
    await user.keyboard("{Enter}");
    expect(document.activeElement).toBe(row(second?.name ?? ""));
    await user.keyboard("{Enter}");
    expect(row(second?.name ?? "")).toBeDefined();
  });

  it("stays with a row that finishes", () => {
    const { list, send } = show("together");
    const running = list()[0] as Download;
    button(`Pause: ${running.name}`).focus();
    send({
      type: "list",
      downloads: list().map((d) =>
        d.id === running.id
          ? { ...d, state: { status: "finished", finishedAt: 0 } }
          : d,
      ),
    });
    expect(document.activeElement).toBe(
      button(`Show in folder: ${running.name}`),
    );
  });

  it("keeps its button when a queued row starts", () => {
    const { list, send } = show("together");
    const queued = list().find((d) => d.state.status === "queued") as Download;
    button(`Cancel: ${queued.name}`).focus();
    send({
      type: "list",
      downloads: list().map((d) =>
        d.id === queued.id
          ? { ...d, state: { status: "running", bytesPerSecond: 1 } }
          : d,
      ),
    });
    expect(document.activeElement).toBe(button(`Cancel: ${queued.name}`));
  });

  it("goes to a row after Clear list", async () => {
    const { user } = show("together");
    button("Clear list").focus();
    await user.keyboard("{Enter}");
    expect(document.activeElement?.closest("[data-row]")).not.toBeNull();
  });

  it("goes to Add download when the last row goes", () => {
    const { send, list } = show("finished");
    button(`Show in folder: ${list()[0]?.name}`).focus();
    send({ type: "list", downloads: [] });
    expect(document.activeElement).toBe(button("Add download"));
  });

  it("stays put through progress while a link is typed", async () => {
    const { user, send, list } = show("running");
    await user.click(button("Add download"));
    await user.keyboard("http://exam");
    send({
      type: "progress",
      items: [
        {
          id: list()[0]?.id ?? "",
          receivedBytes: 1,
          totalBytes: 2,
          bytesPerSecond: 3,
          pieces: null,
        },
      ],
    });
    await user.keyboard("ple.org/a");
    const box = screen.getByLabelText("Link") as HTMLInputElement;
    expect(box.value).toBe("http://example.org/a");
    expect(document.activeElement).toBe(box);
  });
});

describe("Try again", () => {
  it("takes nothing more from the watch that failed", async () => {
    const listeners: ((update: Update) => void)[] = [];
    const { user } = show("empty", {
      watchDownloads: (onUpdate) => {
        listeners.push(onUpdate);
        if (listeners.length === 1) return Promise.reject({ kind: "unknown" });
        onUpdate({ type: "list", downloads: [] });
        return Promise.resolve();
      },
    });
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(listeners).toHaveLength(2);
    act(() =>
      listeners[0]?.({
        type: "closeBlocked",
        downloads: [{ id: "a", name: "old.bin", receivedBytes: 1 }],
      }),
    );
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });
});

// jsdom has no layout, so these give each element a place on the page. The list
// is 400 px tall, and focusing something out of sight scrolls to it, as a
// browser does.
describe("a list that has been scrolled", () => {
  afterEach(() => vi.restoreAllMocks());

  function layOut(top: (element: Element) => number) {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(
      function (this: Element) {
        if (this.tagName === "MAIN") return new DOMRect(0, 0, 600, 400);
        return new DOMRect(0, top(this), 600, 20);
      },
    );
    const main = screen.getByRole("main");
    main.scrollTop = 188;
    const focus = HTMLElement.prototype.focus;
    vi.spyOn(HTMLElement.prototype, "focus").mockImplementation(function (
      this: HTMLElement,
      options?: FocusOptions,
    ) {
      if (!options?.preventScroll) main.scrollTop = 0;
      focus.call(this, options);
    });
    return main;
  }

  const finish = (list: Download[], id: string): Update => ({
    type: "list",
    downloads: list.map((d) =>
      d.id === id ? { ...d, state: { status: "finished", finishedAt: 0 } } : d,
    ),
  });

  it("stays where it is when a download finishes", () => {
    const { list, send } = show("together");
    const running = list()[0] as Download;
    button(`Pause: ${running.name}`).focus();
    const main = layOut(() => 100);
    send(finish(list(), running.id));
    expect(main.scrollTop).toBe(188);
    expect(document.activeElement).toBe(
      button(`Show in folder: ${running.name}`),
    );
  });

  it("keeps the keyboard in sight when its row moves out of sight", () => {
    const { list, send } = show("together");
    const running = list()[0] as Download;
    button(`Pause: ${running.name}`).focus();
    const main = layOut((element) =>
      element.closest("[data-row]")?.getAttribute("data-row") === running.id
        ? 900
        : 100,
    );
    send(finish(list(), running.id));
    expect(main.scrollTop).toBe(188);
    const focused = document.activeElement as HTMLElement;
    // A row itself, so a second Enter does nothing to another download.
    expect(focused.tagName).toBe("LI");
    expect(focused.getBoundingClientRect().top).toBe(100);
  });
});
