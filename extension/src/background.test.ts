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

test.each(["onInstalled", "onStartup"] as const)(
  "%s tells Grab the extension is there, and shows nothing if it cannot",
  async (event) => {
    const { chrome, store } = await start({
      reply: async () => {
        throw new Error("Specified native messaging host not found.");
      },
    });
    chrome.runtime[event].fire();
    await vi.waitFor(() =>
      expect(chrome.runtime.sendNativeMessage).toHaveBeenCalledOnce(),
    );
    expect(chrome.runtime.sendNativeMessage.mock.calls[0]?.[1]).toEqual({
      v: 1,
      type: "ping",
    });
    expect(chrome.action.setBadgeText).not.toHaveBeenCalled();
    expect(store.menuProblem).toBeUndefined();
  },
);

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

test("a picture that is also a link sends the address that was chosen", async () => {
  const { chrome } = await start({ stored: { signin: true } });
  const both = {
    linkUrl: "https://www.youtube.com/watch?v=made-up",
    srcUrl: "https://i.ytimg.com/made-up.jpg",
  };
  chrome.contextMenus.onClicked.fire({ menuItemId: "picture", ...both });
  await vi.waitFor(() =>
    expect(chrome.runtime.sendNativeMessage).toHaveBeenCalledOnce(),
  );
  expect(chrome.runtime.sendNativeMessage.mock.calls[0]?.[1]).toStrictEqual({
    v: 1,
    type: "send",
    url: both.srcUrl,
  });
  expect(chrome.cookies.getAll).not.toHaveBeenCalled();
  chrome.contextMenus.onClicked.fire({ menuItemId: "send", ...both });
  await vi.waitFor(() =>
    expect(chrome.runtime.sendNativeMessage).toHaveBeenCalledTimes(2),
  );
  expect(chrome.runtime.sendNativeMessage.mock.calls[1]?.[1]).toHaveProperty(
    "url",
    both.linkUrl,
  );
});

test.each(["data:image/png;base64,AAAA", "blob:https://a.test/1", undefined])(
  "a picture at %s is not sent, and the button says so",
  async (srcUrl) => {
    const { chrome, store } = await start();
    chrome.contextMenus.onClicked.fire({ menuItemId: "picture", srcUrl });
    await vi.waitFor(() =>
      expect(chrome.action.setBadgeText).toHaveBeenCalledWith({ text: "!" }),
    );
    expect(store.menuProblem).toBe("noAddress");
    expect(chrome.runtime.sendNativeMessage).not.toHaveBeenCalled();
  },
);
