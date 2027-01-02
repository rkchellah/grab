import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { SHOWN_MS } from "./badge";
import { take } from "./catch";
import { fakeChrome, item } from "./fake";

beforeEach(() => vi.useFakeTimers());
afterEach(() => {
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function setup(stored: Record<string, unknown> = {}) {
  const fake = fakeChrome({
    items: [item(), item({ id: 2 })],
    stored: { catch: true, ...stored },
  });
  vi.stubGlobal("chrome", fake.chrome);
  const badge = () => fake.chrome.action.getBadgeText({});
  return { ...fake, badge };
}
const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);

test("a caught download says OK on the icon for a few seconds", async () => {
  const { badge, chrome } = setup();
  await take(item());
  await wait(0);
  expect(await badge()).toBe("OK");
  expect(chrome.action.setTitle).toHaveBeenCalledWith({
    title: "Grab took file.zip",
  });
  await wait(SHOWN_MS);
  expect(await badge()).toBe("");
});

test("a second catch keeps the sign up for its own full time", async () => {
  const { badge } = setup();
  await take(item());
  await wait(SHOWN_MS - 1000);
  await take(item({ id: 2 }));
  await wait(SHOWN_MS - 1000);
  expect(await badge()).toBe("OK");
  await wait(1000);
  expect(await badge()).toBe("");
});

test("a problem waiting to be read is not covered", async () => {
  const { badge, chrome } = setup({ menuProblem: "refused" });
  await chrome.action.setBadgeText({ text: "!" });
  await take(item());
  await wait(SHOWN_MS);
  expect(await badge()).toBe("!");
});

test("a problem that comes after the OK is not taken down with it", async () => {
  const { badge, chrome } = setup();
  await take(item());
  await wait(0);
  await chrome.action.setBadgeText({ text: "!" });
  await wait(SHOWN_MS);
  expect(await badge()).toBe("!");
});

test.each(["setTitle", "setBadgeText", "setBadgeBackgroundColor"] as const)(
  "the download is taken the same when %s fails",
  async (call) => {
    const { chrome, list, store } = setup();
    chrome.action[call].mockRejectedValue(new Error("no"));
    await take(item());
    await wait(SHOWN_MS);
    expect(list.has(1)).toBe(false);
    expect(store).not.toHaveProperty("held:1");
  },
);

test("nothing is said when Grab does not take it", async () => {
  const { chrome } = setup();
  chrome.runtime.sendNativeMessage.mockResolvedValue({
    v: 1,
    type: "error",
    kind: "refused",
  });
  await take(item());
  await wait(0);
  expect(chrome.action.setBadgeText).not.toHaveBeenCalled();
});

test("a worker that starts takes down an OK left from before", async () => {
  const { badge, chrome } = setup();
  await chrome.action.setBadgeText({ text: "OK" });
  vi.resetModules();
  await import("./background");
  await wait(0);
  expect(await badge()).toBe("");
});
