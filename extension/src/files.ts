// The files a web page links to. The page is not trusted: only an address and
// whether the link has a download attribute are taken from it, and every name
// shown comes from the address, so that a link's words cannot call an .exe a
// .pdf.

/**
 * A path with one of these endings is a file: things people download to keep.
 * Web pages are not here, and neither are pictures, which pages link to by the
 * dozen and "Send picture to Grab" already takes.
 */
const ENDINGS = new Set(
  (
    "zip 7z rar tar gz tgz bz2 xz zst iso img " +
    "exe msi msix appx apk dmg pkg deb rpm appimage jar " +
    "pdf epub doc docx xls xlsx ppt pptx odt ods odp csv txt " +
    "mp3 m4a flac wav ogg mp4 mkv webm mov avi"
  ).split(" "),
);

/** The most rows the popup lists. */
export const MOST = 50;
/** Grab's own limit on a link (`LONGEST_LINK` in browser/protocol.rs). */
const LONGEST_LINK = 8192;
const LONGEST_NAME = 120;

export type PageFile = {
  url: string;
  /** For the screen: cleaned, and cut if long. */
  name: string;
  /** For Grab, only when the address itself says what the file is. */
  fileName?: string;
};
export type Found = { files: PageFile[]; more: boolean };

/**
 * Runs inside the page. Chrome sends this function alone, so it can use nothing
 * from outside itself.
 */
export function readLinks() {
  return Array.from(document.querySelectorAll("a[href]"))
    .slice(0, 5000)
    .flatMap((link) =>
      link instanceof HTMLAnchorElement
        ? [{ href: link.href, download: link.hasAttribute("download") }]
        : [],
    );
}

// Control, format and other unseen characters, which can turn the direction of
// text or hide part of a name; and runs of space, which can push an ending out
// of sight.
const UNSEEN = /[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}]/gu;
const SPACES = /[\s\p{Z}]+/gu;

function lastPart(path: string) {
  const part = path.split("/").pop() ?? "";
  let plain = part;
  try {
    plain = decodeURIComponent(part);
  } catch {
    // Not UTF-8: shown as the address writes it.
  }
  // An encoded slash must not look like folders.
  const name = plain.replace(UNSEEN, "").replace(SPACES, " ").trim();
  return name.split(/[\\/]/).pop() ?? "";
}

/** The end is kept: it says what kind of file it is. */
function cut(name: string) {
  const letters = Array.from(name);
  if (letters.length <= LONGEST_NAME) return name;
  return `${letters.slice(0, LONGEST_NAME - 21).join("")}…${letters.slice(-20).join("")}`;
}

function file(entry: unknown): PageFile | null {
  if (typeof entry !== "object" || entry === null) return null;
  const { href, download } = entry as { href?: unknown; download?: unknown };
  if (typeof href !== "string" || href.length > LONGEST_LINK) return null;
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  // The part after # is never sent to a server.
  url.hash = "";
  // GitHub and GitLab show a file under /blob/ as a page, whatever its ending.
  const shown =
    url.pathname.includes("/-/blob/") ||
    (url.hostname === "github.com" && url.pathname.split("/")[3] === "blob");
  if (shown && url.searchParams.get("raw") !== "true") return null;

  const name = lastPart(url.pathname);
  const dot = name.lastIndexOf(".");
  const known = dot > 0 && ENDINGS.has(name.slice(dot + 1).toLowerCase());
  if (!known && download !== true) return null;
  // GitHub names its source archives better than their address does
  // (scrcpy-3.3.zip, not v3.3.zip), with the same ending.
  const archive =
    url.hostname === "github.com" && url.pathname.split("/")[3] === "archive";
  return {
    url: url.href,
    name: cut(name || url.hostname),
    fileName: known && !archive ? name : undefined,
  };
}

/** In the page's order, each address once. Takes anything. */
export function pickFiles(links: unknown): Found {
  const files = new Map<string, PageFile>();
  for (const entry of Array.isArray(links) ? links : []) {
    const found = file(entry);
    if (!found || files.has(found.url)) continue;
    if (files.size === MOST) return { files: [...files.values()], more: true };
    files.set(found.url, found);
  }
  return { files: [...files.values()], more: false };
}

/** Never rejects: a page Chrome will not let us read simply has no list. */
export async function filesOn(tabId: number): Promise<Found> {
  try {
    const [frame] = await chrome.scripting.executeScript({
      target: { tabId },
      func: readLinks,
    });
    return pickFiles(frame?.result);
  } catch {
    return pickFiles([]);
  }
}
