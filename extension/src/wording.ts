import type { Answer } from "./host";

export const NOT_CONNECTED = "Open Grab and press Connect Chrome.";

/** What to tell someone when a link did not get to Grab. */
export const sendProblem: Record<Exclude<Answer, "ok">, string> = {
  unreachable: NOT_CONNECTED,
  grabClosed: "Grab did not open. Open it, then try again.",
  invalidLink: "Grab cannot download this link.",
  tooLarge: "This link is too long for Grab.",
  refused: "Grab did not take this link.",
  badMessage: "Grab did not understand. Update Grab and this extension.",
  newerVersion: "Grab is older than this extension. Update Grab.",
};

// Grab's own time limit ends in "grabClosed" too, and it may still take the
// link after that, so neither answer says it did not.
const NO_ANSWER =
  "No answer from Grab. Open it if it is closed, and look in its list before trying again.";

/** The same for a file in the popup's list, which is sent with "catch". */
export const fileProblem: typeof sendProblem = {
  ...sendProblem,
  unreachable: NO_ANSWER,
  grabClosed: NO_ANSWER,
  // One answer for all of these: Grab does not say which it was.
  refused:
    "Grab could not take this. It may be a web page, need a sign-in, or not answer.",
};

/** The same for the right-click menu, which also sends pictures. */
export const menuProblems = {
  ...sendProblem,
  noAddress:
    "This picture has no address of its own, so Grab cannot fetch it. Use Save image as in Chrome.",
};
