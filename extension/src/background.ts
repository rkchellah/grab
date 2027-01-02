// The service worker. Chrome stops it when it is quiet and starts it again for
// an event, so every listener is added at once, at the top.
import { recover, take } from "./catch";
import { ask, onWeb } from "./host";

let listening = false;

// chrome.downloads is missing until the permission is given, which can be
// while the worker is already running.
function listen() {
  if (listening || !chrome.downloads) return;
  listening = true;
  chrome.downloads.onCreated.addListener((item) => void take(item));
}

listen();
void recover();

chrome.permissions.onAdded.addListener(({ permissions }) => {
  if (!permissions?.includes("downloads")) return;
  listen();
  // Saved here as well as by the popup, which Chrome's question may close.
  void chrome.storage.local.set({ catch: true });
});
chrome.permissions.onRemoved.addListener(({ permissions }) => {
  if (permissions?.includes("downloads"))
    void chrome.storage.local.set({ catch: false });
});

// Nothing to do but wake: recover() above has run.
chrome.runtime.onStartup.addListener(() => {});

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: "send",
    title: "Send to Grab",
    contexts: ["link"],
  });
});

chrome.contextMenus.onClicked.addListener(({ linkUrl }) => {
  void send(linkUrl ?? "");
});

// A menu has nowhere to answer, so a failure marks the button and the popup
// says what happened.
async function send(url: string) {
  const answer = onWeb(url) ? await ask({ type: "send", url }) : "invalidLink";
  const failed = answer !== "ok";
  await chrome.storage.local.set({ menuProblem: failed ? answer : null });
  await chrome.action.setBadgeText({ text: failed ? "!" : "" });
}
