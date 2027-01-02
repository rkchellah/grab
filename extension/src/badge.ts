// What the extension's icon says. "!" is a problem waiting to be read. "OK" is
// a download Grab has just taken: Chrome's own vanishes, so something must say
// where it went. Nothing here may throw: a sign that cannot be shown must not
// change what happens to a download.
// https://developer.chrome.com/docs/extensions/reference/api/action

const TAKEN = "OK";
const GREEN = "#1a7f37";
const RED = "#b3261e";
export const SHOWN_MS = 5000;

let timer: ReturnType<typeof setTimeout> | undefined;

export async function showTaken(name: string) {
  try {
    await chrome.action.setTitle({
      title: `Grab took ${name || "your last download"}`,
    });
    const { menuProblem } = await chrome.storage.local.get("menuProblem");
    if (typeof menuProblem === "string") return;
    await chrome.action.setBadgeBackgroundColor({ color: GREEN });
    await chrome.action.setBadgeText({ text: TAKEN });
    // Well inside the 30 quiet seconds after which Chrome stops a worker.
    clearTimeout(timer);
    timer = setTimeout(() => void clearTaken(), SHOWN_MS);
  } catch {
    // Only the sign is lost.
  }
}

/** Takes down the "OK", and only that: a "!" stays. */
export async function clearTaken() {
  try {
    if ((await chrome.action.getBadgeText({})) === TAKEN)
      await chrome.action.setBadgeText({ text: "" });
  } catch {
    // The next wake tries again.
  }
}

export async function showProblem(failed: boolean) {
  if (failed) await chrome.action.setBadgeBackgroundColor({ color: RED });
  await chrome.action.setBadgeText({ text: failed ? "!" : "" });
}
