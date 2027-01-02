// Talks to Grab. Chrome starts one host process for each message:
// https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging
const HOST = "io.github.rkchellah.grab";

// Grab answers within 20 s. This stays under the 30 s of quiet after which
// Chrome may stop the service worker, and a timer does not hold that off:
// https://developer.chrome.com/docs/extensions/develop/concepts/service-workers/lifecycle
export const WAIT_MS = 22_000;

/** One cookie, as the contract with Grab has it. */
export type Cookie = {
  name: string;
  value: string;
  domain: string;
  path: string;
  secure: boolean;
  /** Whole seconds since 1970. */
  expires?: number;
};

export type Message =
  | { type: "ping" }
  | { type: "send"; url: string; cookies?: Cookie[] }
  | { type: "catch"; url: string; fileName?: string; size?: number };

const ERRORS = [
  "grabClosed",
  "invalidLink",
  "badMessage",
  "tooLarge",
  "newerVersion",
  "refused",
] as const;

export type Answer =
  | "ok"
  | (typeof ERRORS)[number]
  /** Chrome could not run the host, or it gave no answer that makes sense. */
  | "unreachable";

function read(reply: unknown): Answer {
  if (typeof reply !== "object" || reply === null) return "unreachable";
  const { type, kind } = reply as { type?: unknown; kind?: unknown };
  if (type === "ok") return "ok";
  return (
    (type === "error" && ERRORS.find((code) => code === kind)) || "unreachable"
  );
}

/** Never rejects. */
export async function ask(message: Message): Promise<Answer> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => {
    timer = setTimeout(resolve, WAIT_MS, null);
  });
  try {
    const reply = chrome.runtime.sendNativeMessage(HOST, { v: 1, ...message });
    return read(await Promise.race([reply, late]));
  } catch {
    return "unreachable";
  } finally {
    clearTimeout(timer);
  }
}

export const onWeb = (url: string) => /^https?:\/\//i.test(url);
