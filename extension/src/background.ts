// The service worker. Chrome stops it when it is quiet and starts it again for
// an event, so every listener is added at once, at the top.
import { clearTaken, showProblem } from "./badge";
import { recover, take } from "./catch";
import { type Answer, ask, onWeb } from "./host";
import { SIGN_IN, sendLink } from "./signin";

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
// A worker that is only now starting has no timer left, so an "OK" still on the
// icon is an old one: Chrome stopped the worker before it could take it down.
void clearTaken();

const names = (granted: Granted, wanted: string[] | undefined) =>
  wanted?.some((one) =>
    [...(granted.permissions ?? []), ...(granted.origins ?? [])].includes(one),
  );

// The switches are saved here as well as by the popup, which Chrome's question
// may close. Only the popup asks, after its warning.
chrome.permissions.onAdded.addListener((granted) => {
  if (names(granted, ["downloads"])) {
    listen();
    void chrome.storage.local.set({ catch: true });
  }
  if (names(granted, SIGN_IN.permissions))
    void chrome.storage.local.set({ signin: true });
});
chrome.permissions.onRemoved.addListener((removed) => {
  if (names(removed, ["downloads"]))
    void chrome.storage.local.set({ catch: false });
  if (names(removed, [...SIGN_IN.permissions, ...SIGN_IN.origins]))
    void chrome.storage.local.set({ signin: false });
});

// Tells Grab that the extension is there, so that Grab stops waiting for it.
// A ping never opens Grab, and nothing is shown if it is not answered.
const hello = () => void ask({ type: "ping" });

chrome.runtime.onStartup.addListener(hello);

chrome.runtime.onInstalled.addListener(() => {
  hello();
  chrome.contextMenus.create({
    id: "send",
    title: "Send to Grab",
    contexts: ["link"],
  });
  chrome.contextMenus.create({
    id: "picture",
    title: "Send picture to Grab",
    contexts: ["image"],
  });
});

// A picture that is also a link has both entries, each with its own address:
// srcUrl is the picture's, linkUrl where the link goes.
// https://developer.chrome.com/docs/extensions/reference/api/contextMenus
chrome.contextMenus.onClicked.addListener(({ menuItemId, linkUrl, srcUrl }) => {
  void (menuItemId === "picture"
    ? sendPicture(srcUrl ?? "")
    : send(linkUrl ?? ""));
});

async function send(url: string) {
  report(onWeb(url) ? await sendLink(url) : "invalidLink");
}

// A picture never takes the sign-in with it. One that lives inside the page
// (data:, blob:) has no address Grab could fetch.
async function sendPicture(url: string) {
  report(onWeb(url) ? await ask({ type: "send", url }) : "noAddress");
}

// A menu has nowhere to answer, so a failure marks the button and the popup
// says what happened.
async function report(answer: Answer | "noAddress") {
  const failed = answer !== "ok";
  await chrome.storage.local.set({ menuProblem: failed ? answer : null });
  await showProblem(failed);
}
