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
