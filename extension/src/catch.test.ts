import { afterEach, expect, test, vi } from "vitest";
import { recover, take } from "./catch";
import { fakeChrome, item } from "./fake";
import { WAIT_MS } from "./host";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function setup(options: Parameters<typeof fakeChrome>[0] = {}) {
  const fake = fakeChrome({
    items: [item()],
    ...options,
    stored: { catch: true, ...options.stored },
  });
  vi.stubGlobal("chrome", fake.chrome);
  return { ...fake, downloads: fake.chrome.downloads };
}
const held = (store: object) =>
  Object.keys(store).filter((key) => key.startsWith("held:"));

test("after ok Chrome's download is cancelled and erased", async () => {
  const { chrome, downloads, list, store } = setup();
  await take(item());
  expect(chrome.runtime.sendNativeMessage).toHaveBeenCalledWith(
    "io.github.rkchellah.grab",
    {
      v: 1,
      type: "catch",
      url: "https://cdn.example.com/file.zip",
      fileName: "file.zip",
      size: 1000,
    },
  );
  expect(downloads.pause).toHaveBeenCalled();
  expect(list.size).toBe(0);
  expect(held(store)).toEqual([]);
});

test("an unknown name and size are left out", async () => {
  const { chrome } = setup();
  await take(item({ filename: "", totalBytes: -1 }));
  expect(chrome.runtime.sendNativeMessage.mock.calls[0]?.[1]).toStrictEqual({
    v: 1,
    type: "catch",
    url: "https://cdn.example.com/file.zip",
    fileName: undefined,
    size: undefined,
  });
});

test.each([
  ["Grab is closed", { v: 1, type: "error", kind: "grabClosed" }],
  ["Grab refuses", { v: 1, type: "error", kind: "refused" }],
  ["nonsense comes back", "what"],
])("Chrome carries on when %s", async (_, answer) => {
  const { downloads, list, store } = setup({ reply: async () => answer });
  await take(item());
  expect(downloads.cancel).not.toHaveBeenCalled();
  expect(list.get(1)?.paused).toBe(false);
  expect(held(store)).toEqual([]);
});

test("Chrome carries on when the host cannot be started", async () => {
  const { list } = setup({
    reply: () => Promise.reject(new Error("host not found")),
  });
  await take(item());
  expect(list.get(1)?.paused).toBe(false);
});

test("Chrome carries on when no answer comes in time", async () => {
  vi.useFakeTimers();
  const { list, downloads } = setup({ reply: () => new Promise(() => {}) });
  const done = take(item());
  await vi.advanceTimersByTimeAsync(WAIT_MS);
  await done;
  expect(list.get(1)?.paused).toBe(false);
  expect(downloads.cancel).not.toHaveBeenCalled();
});

test.each([
  ["incognito", { incognito: true }],
  ["a blob", { finalUrl: "blob:https://example.com/1" }],
  ["a data link", { finalUrl: "data:text/plain,hi" }],
  ["already finished", { state: "complete" as const }],
])("leaves %s alone", async (_, change) => {
  const { chrome, downloads } = setup();
  await take(item(change));
  expect(downloads.pause).not.toHaveBeenCalled();
  expect(chrome.runtime.sendNativeMessage).not.toHaveBeenCalled();
});

test("does nothing while the switch is off", async () => {
  const { downloads } = setup({ stored: { catch: false } });
  await take(item());
  expect(downloads.pause).not.toHaveBeenCalled();
});

test("does not ask Grab about a download it could not pause", async () => {
  const done = item({ state: "complete" });
  const { chrome, store } = setup({ items: [done] });
  await take(item());
  expect(chrome.runtime.sendNativeMessage).not.toHaveBeenCalled();
  expect(held(store)).toEqual([]);
});

test("on waking, resumes what was left paused", async () => {
  const { list, store } = setup({
    items: [item({ paused: true })],
    stored: { "held:1": "asking" },
  });
  await recover();
  expect(list.get(1)?.paused).toBe(false);
  expect(held(store)).toEqual([]);
});

test("on waking, finishes removing what Grab had taken", async () => {
  const { list, store } = setup({
    items: [item({ paused: true })],
    stored: { "held:1": "taken" },
  });
  await recover();
  expect(list.size).toBe(0);
  expect(held(store)).toEqual([]);
});

test("recovery leaves alone what is being asked about", async () => {
  let answer: (reply: unknown) => void = () => {};
  const { downloads } = setup({
    reply: () =>
      new Promise((resolve) => {
        answer = resolve;
      }),
  });
  const done = take(item());
  await vi.waitFor(() => expect(downloads.pause).toHaveBeenCalled());
  await recover();
  expect(downloads.resume).not.toHaveBeenCalled();
  answer({ v: 1, type: "ok" });
  await done;
});

test("keeps the note while a download cannot be resumed", async () => {
  const { downloads, store } = setup({
    items: [item({ paused: true })],
    stored: { "held:1": "asking" },
  });
  downloads.resume.mockRejectedValueOnce(new Error("no"));
  await recover();
  expect(held(store)).toEqual(["held:1"]);
});

const MARKED = [
  "file",
  "url",
  "content",
  "uncommon",
  "host",
  "unwanted",
  "asyncScanning",
  "passwordProtected",
  "deepScannedSafe",
  "a value Chrome adds later",
];

test.each(MARKED)("a download marked %s stays in Chrome", async (danger) => {
  const { chrome, downloads, store } = setup({ items: [item({ danger })] });
  await take(item({ danger }));
  expect(downloads.pause).not.toHaveBeenCalled();
  expect(downloads.cancel).not.toHaveBeenCalled();
  expect(chrome.runtime.sendNativeMessage).not.toHaveBeenCalled();
  expect(held(store)).toEqual([]);
});

test("one the user has accepted is caught", async () => {
  const accepted = item({ danger: "accepted" });
  const { list } = setup({ items: [accepted] });
  await take(accepted);
  expect(list.size).toBe(0);
});

test("a mark that came before Grab is asked keeps Grab out of it", async () => {
  const { chrome, list, store } = setup({
    items: [item({ danger: "content" })],
  });
  await take(item());
  expect(chrome.runtime.sendNativeMessage).not.toHaveBeenCalled();
  expect(list.get(1)?.paused).toBe(false);
  expect(held(store)).toEqual([]);
});

test("a mark that comes while Grab is asked gives the download back", async () => {
  const fake = setup({
    reply: async () => {
      const one = fake.list.get(1);
      if (one) one.danger = "uncommon";
      return { v: 1, type: "ok" };
    },
  });
  await take(item());
  expect(fake.downloads.cancel).not.toHaveBeenCalled();
  expect(fake.downloads.erase).not.toHaveBeenCalled();
  expect(fake.list.get(1)?.paused).toBe(false);
  expect(held(fake.store)).toEqual([]);
});

test("Chrome keeps the download when it cannot say whether it is marked", async () => {
  const { downloads, list } = setup();
  downloads.search.mockRejectedValue(new Error("no"));
  await take(item());
  expect(downloads.cancel).not.toHaveBeenCalled();
  expect(list.get(1)?.paused).toBe(false);
});
