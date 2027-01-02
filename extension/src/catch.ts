// Hands a download of Chrome's to Grab. The rule: a download is never lost.
// It is paused, not cancelled, until Grab says it has saved the link.
import { showTaken } from "./badge";
import { ask, onWeb } from "./host";

// One key for each download we hold, so that two at once cannot undo each
// other. Download ids stay the same across restarts of Chrome.
const PREFIX = "held:";
const key = (id: number) => `${PREFIX}${id}`;

// The ones being dealt with now, which recovery must leave alone.
const busy = new Set<number>();

// Catching cancels Chrome's copy, and Chrome's own warning with it, so only a
// download Chrome has no doubt about is taken. Of DangerType, these are the two
// described as no known danger, or as accepted by the user. Every other value,
// also one that is not described or not known here, stays in Chrome.
// https://developer.chrome.com/docs/extensions/reference/api/downloads
const FINE = ["safe", "accepted"];
const fine = (item?: DownloadItem) =>
  item !== undefined && FINE.includes(item.danger);

/** What Chrome says about it now: the mark can come after it has begun. */
async function stillFine(id: number) {
  try {
    const [item] = (await chrome.downloads?.search({ id })) ?? [];
    return fine(item);
  } catch {
    return false;
  }
}

export async function catching(): Promise<boolean> {
  const { catch: on } = await chrome.storage.local.get("catch");
  return on === true;
}

/** Gives Chrome its download back. */
async function release(id: number) {
  try {
    await chrome.downloads?.resume(id);
  } catch {
    const [item] = (await chrome.downloads?.search({ id })) ?? [];
    // Still held: keep the note, and try again the next time we wake.
    if (item?.paused) return;
  }
  await chrome.storage.local.remove(key(id));
}

/** Grab has it, so Chrome's copy goes. */
async function drop(id: number) {
  await chrome.downloads?.cancel(id);
  await chrome.downloads?.erase({ id });
  await chrome.storage.local.remove(key(id));
}

export async function take(item: DownloadItem) {
  const url = item.finalUrl || item.url;
  if (item.incognito || item.state !== "in_progress" || !onWeb(url)) return;
  if (!fine(item)) return;
  busy.add(item.id);
  try {
    if (!(await catching())) return;
    // Noted before pausing: if Chrome stops us here, recover() finds it.
    await chrome.storage.local.set({ [key(item.id)]: "asking" });
    try {
      await chrome.downloads?.pause(item.id);
    } catch {
      // It has finished or failed already. It stays Chrome's.
      await chrome.storage.local.remove(key(item.id));
      return;
    }
    // Before Grab hears of it: once told, it downloads the link itself.
    if (!(await stillFine(item.id))) return await release(item.id);
    const answer = await ask({
      type: "catch",
      url,
      // The name only: Grab has no use for Chrome's folder.
      fileName: item.filename.split(/[\\/]/).pop() || undefined,
      size: item.totalBytes > 0 ? item.totalBytes : undefined,
    });
    // Marked while Grab was being asked: Chrome keeps its copy and its warning.
    if (answer !== "ok" || !(await stillFine(item.id)))
      return await release(item.id);
    await chrome.storage.local.set({ [key(item.id)]: "taken" });
    // Not awaited: removing Chrome's copy does not wait for a sign.
    void showTaken(item.filename.split(/[\\/]/).pop() ?? "");
    await drop(item.id);
  } finally {
    busy.delete(item.id);
  }
}

/** Finishes what was cut short when the service worker was stopped. */
export async function recover() {
  if (!chrome.downloads) return;
  const held = await chrome.storage.local.get(null);
  for (const [name, state] of Object.entries(held)) {
    const id = Number(name.slice(PREFIX.length));
    if (!name.startsWith(PREFIX) || busy.has(id)) continue;
    if (state === "taken") await drop(id);
    else await release(id);
  }
}
