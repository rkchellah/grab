// @vitest-environment jsdom

import { screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Download } from "./contract";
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
