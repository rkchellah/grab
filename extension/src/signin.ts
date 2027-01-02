// The user's YouTube sign-in: the cookies of youtube.com, read at the moment a
// YouTube link is sent. They are never stored here, never logged and never put
// in an error.
// https://developer.chrome.com/docs/extensions/reference/api/cookies
// biome-ignore lint/style/noRestrictedImports: the shared index would bring React into the service worker.
import { isYouTubeHost } from "../../src/shared/youtube";
import { ask, type Cookie } from "./host";

export const SIGN_IN = {
  permissions: ["cookies"],
  origins: ["https://*.youtube.com/*"],
};

// Grab refuses the whole message for one tab or line break in a cookie.
const clean = (...parts: string[]) =>
  !parts.some((part) => /\p{Cc}/u.test(part));

/** By the address's real host, so that a look-alike does not pass. */
export function isYouTube(link: string): boolean {
  try {
    const { protocol, hostname } = new URL(link);
    return (
      (protocol === "https:" || protocol === "http:") && isYouTubeHost(hostname)
    );
  } catch {
    return false;
  }
}

export async function signingIn(): Promise<boolean> {
  const { signin } = await chrome.storage.local.get("signin");
  // The permission can be taken away in Chrome's settings at any time.
  return signin === true && (await chrome.permissions.contains(SIGN_IN));
}

// Without a partitionKey, getAll gives the unpartitioned cookies, which are the
// ones youtube.com sets for itself.
async function cookiesFor(link: string): Promise<Cookie[]> {
  if (!isYouTube(link) || !(await signingIn())) return [];
  const all = (await chrome.cookies?.getAll({ domain: "youtube.com" })) ?? [];
  return all
    .filter(
      ({ name, value, domain, path }) =>
        isYouTubeHost(domain.replace(/^\./, "")) &&
        clean(name, value, domain, path),
    )
    .map(({ name, value, domain, path, secure, expirationDate }) => ({
      name,
      value,
      domain,
      path,
      secure,
      // Left out for a cookie that lasts until Chrome closes.
      expires:
        expirationDate === undefined ? undefined : Math.floor(expirationDate),
    }));
}

/** Sends a link to Grab's add dialog, with the sign-in if it may go along. */
export async function sendLink(url: string) {
  // A link still goes if the cookies cannot be read. Grab says which it got.
  const cookies = await cookiesFor(url).catch(() => []);
  return ask(
    cookies.length ? { type: "send", url, cookies } : { type: "send", url },
  );
}
