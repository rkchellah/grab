// Every sentence that explains a GrabError.
import type { Download, GrabError } from "./contract";
import { formatSize } from "./format";

const ERROR_KINDS: Record<GrabError["kind"], true> = {
  invalidLink: true,
  webPage: true,
  notFound: true,
  accessDenied: true,
  network: true,
  server: true,
  diskFull: true,
  cannotWrite: true,
  fileChanged: true,
  fileMissing: true,
  engine: true,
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

// Only checking a new link gives this, so the row and button texts reuse it.
const WEB_PAGE =
  "This link is a web page, not a file. Grab cannot download videos from websites yet.";

/** Shown under the link field, and for anything else in the add dialog. */
export function linkErrorText(error: GrabError): string {
  switch (error.kind) {
    case "invalidLink":
      return "This is not a link Grab can use. It has to start with http:// or https://.";
    case "webPage":
      return WEB_PAGE;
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
    case "outOfDate":
    case "unknown":
      return "Something went wrong. Try again.";
  }
}

function failureReason(download: Download, error: GrabError): string {
  switch (error.kind) {
    case "invalidLink":
      return "This link does not work. Copy it again from the page you got it from.";
    case "webPage":
      return WEB_PAGE;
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
    case "outOfDate":
    case "unknown":
      return "Something went wrong. Retry.";
  }
}

/** Shown on a failed row, with what Retry will do to the part already saved. */
export function failureText(download: Download, error: GrabError): string {
  const reason = failureReason(download, error);
  if (error.kind === "fileChanged") return reason;
  if (!download.canResume)
    return `${reason} This server cannot resume, so Retry starts again from zero.`;
  const keeps = ["network", "diskFull", "engine", "cannotWrite", "server"];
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
