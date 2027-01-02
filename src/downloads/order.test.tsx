// @vitest-environment jsdom
// The newest download is on top, without changing the order the queue starts in.

import { cleanup } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import type { Download } from "./contract";
import { rows, show } from "./testing";

afterEach(cleanup);

const names = (downloads: Download[]) => downloads.map((d) => d.name);
// The names as they appear on screen, among those asked about.
const shown = (wanted: string[]) =>
  rows()
    .map((r) => wanted.find((name) => r.textContent?.includes(name)))
    .filter((name) => name !== undefined);

const STATES = {
  running: { status: "running", bytesPerSecond: 1 },
  queued: { status: "queued" },
} as const;

function screenOf(made: [string, Download["state"]][]) {
  const view = show("together");
  const [source] = view.list() as [Download];
  const downloads = made.map(([name, state]) => ({
    ...source,
    id: name,
    name,
    state,
  }));
  view.send({ type: "list", downloads });
  return { ...view, downloads };
}
const done = (finishedAt: number): Download["state"] => ({
  status: "finished",
  finishedAt,
});

test("newest on top, except the queue, which starts from its top", () => {
  const { downloads } = screenOf([
    ["run-old", STATES.running],
    ["queue-first", STATES.queued],
    ["done-late", done(300)],
    ["run-new", STATES.running],
    ["queue-second", STATES.queued],
    ["done-early", done(100)],
    ["tie-first", done(200)],
    ["tie-second", done(200)],
  ]);
  const before = names(downloads);
  expect(shown(before)).toEqual([
    "run-new",
    "run-old",
    "queue-first",
    "queue-second",
    "done-late",
    "tie-second",
    "tie-first",
    "done-early",
  ]);
  expect(names(downloads)).toEqual(before);
});

test("a download that finishes lands on top of Finished", () => {
  const { downloads, send } = screenOf([
    ["going", STATES.running],
    ["done-first", done(100)],
    ["done-second", done(200)],
  ]);
  send({
    type: "list",
    downloads: downloads.map((d) =>
      d.id === "going" ? { ...d, state: done(300) } : d,
    ),
  });
  expect(shown(names(downloads))).toEqual([
    "going",
    "done-second",
    "done-first",
  ]);
});
