import { afterEach, expect, test, vi } from "vitest";
import { fakeChrome } from "./fake";

afterEach(() => vi.unstubAllGlobals());

async function start(options: Parameters<typeof fakeChrome>[0] = {}) {
  const fake = fakeChrome(options);
  vi.stubGlobal("chrome", fake.chrome);
  vi.resetModules();
  await import("./background");
  return fake;
}

test("the menu sends a link and marks the button if that fails", async () => {
  const { chrome, store } = await start({
    reply: async () => ({ v: 1, type: "error", kind: "refused" }),
  });
  chrome.contextMenus.onClicked.fire({ linkUrl: "https://example.com/a" });
  await vi.waitFor(() =>
    expect(chrome.action.setBadgeText).toHaveBeenCalledWith({ text: "!" }),
  );
  expect(store.menuProblem).toBe("refused");
});

test("the permission switches catching on, and its loss off", async () => {
  const { chrome, store } = await start();
  chrome.permissions.onAdded.fire({ permissions: ["downloads"] });
  expect(store.catch).toBe(true);
  chrome.permissions.onRemoved.fire({ permissions: ["downloads"] });
  expect(store.catch).toBe(false);
  expect(chrome.downloads.onCreated.listeners).toHaveLength(1);
});

test("adds the menu when installed", async () => {
  const { chrome } = await start();
  chrome.runtime.onInstalled.fire();
  expect(chrome.contextMenus.create).toHaveBeenCalledWith({
    id: "send",
    title: "Send to Grab",
    contexts: ["link"],
  });
});

test("a right-clicked YouTube link takes the cookies along", async () => {
  const { chrome } = await start({
    stored: { signin: true },
    cookies: [
      {
        name: "SID",
        value: "made-up",
        domain: ".youtube.com",
        path: "/",
        secure: true,
      },
    ],
  });
  chrome.contextMenus.onClicked.fire({ linkUrl: "https://youtu.be/1" });
  await vi.waitFor(() =>
    expect(chrome.runtime.sendNativeMessage).toHaveBeenCalled(),
  );
  expect(chrome.runtime.sendNativeMessage.mock.calls[0]?.[1]).toHaveProperty(
    "cookies",
  );
});

test("losing either sign-in permission switches it off", async () => {
  const { chrome, store } = await start();
  chrome.permissions.onAdded.fire({ permissions: ["cookies"] });
  expect(store.signin).toBe(true);
  chrome.permissions.onRemoved.fire({ origins: ["https://*.youtube.com/*"] });
  expect(store.signin).toBe(false);
});
