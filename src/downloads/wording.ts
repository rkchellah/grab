// Every sentence that explains a GrabError.
import { isYouTubeHost } from "../shared";
import type { Download, GrabError } from "./contract";
import { formatSize } from "./format";

const ERROR_KINDS: Record<GrabError["kind"], true> = {
  invalidLink: true,
  notFound: true,
  accessDenied: true,
  network: true,
  server: true,
  diskFull: true,
  cannotWrite: true,
  fileChanged: true,
  fileMissing: true,
  engine: true,
  videoGone: true,
  signInNeeded: true,
  robotCheck: true,
  liveVideo: true,
  noVideo: true,
  videoHelper: true,
  nameTaken: true,
  nameNotAllowed: true,
  outOfDate: true,
  unknown: true,
};

/** A rejected command is untrusted until it has a kind we know. */
export function toGrabError(value: unknown): GrabError {
  if (
    typeof value === "object" &&
    value !== null &&
    "kind" in value &&
    typeof value.kind === "string" &&
    Object.hasOwn(ERROR_KINDS, value.kind)
  ) {
    return value as GrabError;
  }
  return { kind: "unknown" };
}

function diskFull(error: Extract<GrabError, { kind: "diskFull" }>): string {
  const space =
    error.neededBytes === null
      ? "some space"
      : `at least ${formatSize(error.neededBytes)}`;
  return `Drive ${error.drive} is full. Free ${space}`;
}

// The same under the link field and on a failed row.
const SIGN_IN =
  "This video can only be watched after signing in. Grab cannot sign in, so it cannot download it.";
const NO_VIDEO =
  "Grab found no video here. For a file, press the page's download button with Let Grab catch downloads on. For a picture, right-click it and choose Send picture to Grab. For a video, open it and copy its link.";
const HELPER =
  "The part of Grab that finds videos has stopped or is too old, so this website does not work right now.";
const ROBOT =
  "The website is not letting Grab in right now, because it thinks Grab is a robot. Wait a while, then";
const LIVE = "This video is live. Grab cannot download live video.";

// For YouTube there is a way in: the sign-in that comes with a link from Chrome.
// Grab forgets it when it closes.
const FROM_CHROME =
  "Send it from Chrome with Use my YouTube sign-in turned on.";
// With the sign-in already used, asking for it again would go round in a circle,
// with an account at risk.
const STILL_REFUSED =
  "YouTube is not letting Grab in, even with your sign-in. Wait a while before you try again.";

function youTubeRefusal(
  { kind }: GrabError,
  // What the button beside the words does: "Retry", or "Try again".
  again: string,
  signedIn = false,
): string | null {
  if (kind !== "signInNeeded" && kind !== "robotCheck") return null;
  if (signedIn) return STILL_REFUSED;
  if (kind === "signInNeeded")
    return `This video can only be watched after signing in. ${FROM_CHROME}`;
  // It comes and goes, so waiting is tried before risking an account.
  return `YouTube is not letting Grab in right now, because it thinks Grab is a robot. ${again} in a moment. If it keeps happening, send the video from Chrome with Use my YouTube sign-in turned on.`;
}

function onYouTube(link: string): boolean {
  try {
    return isYouTubeHost(new URL(link.trim()).hostname);
  } catch {
    return false;
  }
}

const NAME_TAKEN =
  "There is already a file with this name in the folder. Choose another name.";
const NAME_NOT_ALLOWED =
  'Windows does not allow this name. Choose another, without any of \\ / : * ? " < > |.';

/** Shown under the link field, and for anything else in the add dialog. */
export function linkErrorText(
  error: GrabError,
  link = "",
  // The sign-in went along with this link.
  signedIn = false,
): string {
  const refusal = onYouTube(link)
    ? youTubeRefusal(error, "Try again", signedIn)
    : null;
  if (refusal) return refusal;
  switch (error.kind) {
    case "invalidLink":
      return "This is not a link Grab can use. It has to start with http:// or https://.";
    case "notFound":
      return "There is no file at this link. Check the address and try again.";
    case "accessDenied":
      return "The website refused access. This file may need you to sign in on the website first.";
    case "network":
      return "Grab could not reach this website. Check the link and your internet connection, then try again.";
    case "server":
      return "The website had a problem. Wait a while, then try again.";
    case "diskFull":
      return `${diskFull(error)}, then try again.`;
    case "cannotWrite":
      return "Grab cannot save to this folder. Choose another folder.";
    case "fileChanged":
      return "The file at this link has changed. Check the link again.";
    case "fileMissing":
      return "The file could not be found. Check the link again.";
    case "engine":
      return "The part of Grab that downloads files has stopped. Close Grab and open it again.";
    case "videoGone":
      return "This video is private or has been removed. Check the link, or ask the person who shared it.";
    case "signInNeeded":
      return SIGN_IN;
    case "robotCheck":
      return `${ROBOT} try again later.`;
    case "liveVideo":
      return `${LIVE} Try again after it has ended.`;
    case "noVideo":
      return NO_VIDEO;
    case "videoHelper":
      return HELPER;
    case "nameTaken":
      return NAME_TAKEN;
    case "nameNotAllowed":
      return NAME_NOT_ALLOWED;
    case "outOfDate":
    case "unknown":
      return "Something went wrong. Try again.";
  }
}

function failureReason(download: Download, error: GrabError): string {
  const refusal = isYouTubeHost(download.host)
    ? youTubeRefusal(error, "Retry")
    : null;
  if (refusal) return refusal;
  switch (error.kind) {
    case "invalidLink":
      return "This link does not work. Copy it again from the page you got it from.";
    case "notFound":
      return "The file is no longer at this link. Check the page you got it from for a new one.";
    case "accessDenied":
      return "The website refused access. This file may need you to sign in on the website first.";
    case "network":
      return download.canResume
        ? "The connection was lost. Check your internet connection, then retry."
        : "The connection was lost.";
    case "server":
      return "The website had a problem. Wait a while, then retry.";
    case "diskFull":
      return `${diskFull(error)}, then retry.`;
    case "cannotWrite":
      return "Grab cannot save to this folder. Check that it exists and is not blocked, then retry.";
    case "fileChanged":
      return "The file online has changed since this download started. Retry starts again from zero.";
    case "fileMissing":
      return "The file is no longer in its folder. It may have been moved or deleted.";
    case "engine":
      return "The part of Grab that downloads files has stopped. Close Grab, open it again, then retry.";
    case "videoGone":
      return "This video is private or has been removed.";
    case "signInNeeded":
      return SIGN_IN;
    case "robotCheck":
      return `${ROBOT} retry later.`;
    case "liveVideo":
      return `${LIVE} Retry after it has ended.`;
    case "noVideo":
      return NO_VIDEO;
    case "videoHelper":
      return HELPER;
    // Only renaming gives these, and that never fails a download.
    case "nameTaken":
    case "nameNotAllowed":
    case "outOfDate":
    case "unknown":
      return "Something went wrong. Retry.";
  }
}

/** Shown on a failed row, with what Retry will do to the part already saved. */
export function failureText(download: Download, error: GrabError): string {
  const reason = failureReason(download, error);
  // Nothing about resuming: these are about the video, not the connection.
  const final = [
    "fileChanged",
    "videoGone",
    "signInNeeded",
    "liveVideo",
    "noVideo",
  ];
  if (final.includes(error.kind)) return reason;
  if (!download.canResume)
    return `${reason} This server cannot resume, so Retry starts again from zero.`;
  const keeps = [
    "network",
    "diskFull",
    "engine",
    "cannotWrite",
    "server",
    "robotCheck",
    "videoHelper",
  ];
  if (download.receivedBytes > 0 && keeps.includes(error.kind))
    return `${reason} The part you have is kept.`;
  return reason;
}

/** Shown in the bottom strip when a button in the list fails. */
export function commandErrorText(
  failed: string,
  error: GrabError,
  name?: string,
): string {
  if (error.kind === "fileMissing" && name)
    return `${name} is no longer in its folder. It may have been moved or deleted.`;
  return `Could not ${failed}. ${linkErrorText(error)}`;
}

export const TOO_LATE_TO_UNDO =
  "Too late to undo. The queued downloads have been removed.";
