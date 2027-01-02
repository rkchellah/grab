import { useEffect, useState } from "react";
import { plainButton } from "../../src/shared";
import { catching } from "./catch";
import { ask, onWeb } from "./host";
import { NOT_CONNECTED, sendProblem } from "./wording";

const DOWNLOADS = { permissions: ["downloads"] };
const REFUSED = "Chrome did not give permission, so downloads stay in Chrome.";

type Link = "checking" | "connected" | "apart";

export function Popup() {
  const [link, setLink] = useState<Link>("checking");
  const [url, setUrl] = useState<string | null>(null);
  const [sending, setSending] = useState<"no" | "now" | "done">("no");
  const [problem, setProblem] = useState("");
  const [on, setOn] = useState(false);

  // A Grab that is closed still counts: sending opens it.
  async function connect() {
    setLink("checking");
    const answer = await ask({ type: "ping" });
    setLink(answer === "unreachable" ? "apart" : "connected");
  }

  // biome-ignore lint/correctness/useExhaustiveDependencies: once, on opening
  useEffect(() => {
    void connect();
    void chrome.tabs
      .query({ active: true, currentWindow: true })
      .then(([tab]) => setUrl(tab?.url ?? ""));
    void Promise.all([catching(), chrome.permissions.contains(DOWNLOADS)]).then(
      ([wanted, allowed]) => setOn(wanted && allowed),
    );
    // What went wrong with the right-click menu, shown once.
    void chrome.storage.local.get("menuProblem").then(({ menuProblem }) => {
      if (typeof menuProblem !== "string") return;
      if (menuProblem in sendProblem)
        setProblem(sendProblem[menuProblem as keyof typeof sendProblem]);
      void chrome.storage.local.remove("menuProblem");
      void chrome.action.setBadgeText({ text: "" });
    });
  }, []);

  async function send(page: string) {
    setSending("now");
    setProblem("");
    const answer = await ask({ type: "send", url: page });
    setSending(answer === "ok" ? "done" : "no");
    if (answer === "unreachable") setLink("apart");
    else if (answer !== "ok") setProblem(sendProblem[answer]);
  }

  async function toggle(wanted: boolean) {
    setProblem("");
    setOn(wanted);
    if (!wanted) {
      await chrome.storage.local.set({ catch: false });
      await chrome.permissions.remove(DOWNLOADS);
      return;
    }
    // Asked first, with no wait before it: Chrome allows it only in the click.
    const given = await chrome.permissions
      .request(DOWNLOADS)
      .catch(() => false);
    if (given) await chrome.storage.local.set({ catch: true });
    else {
      setOn(false);
      setProblem(REFUSED);
    }
  }

  const apart = link === "apart";
  const cannot = url !== null && !onWeb(url);
  const alert = apart ? NOT_CONNECTED : problem;

  return (
    <div className="w-80 bg-panel text-ink">
      <header className="flex items-center justify-between px-4 pt-3">
        <h1 className="flex items-center gap-2 font-display font-semibold text-base">
          <img src="32.png" alt="" width="16" height="16" />
          Grab
        </h1>
        {link !== "checking" && (
          <span className="flex items-center gap-1.5 text-[13px] text-soft">
            <i
              aria-hidden="true"
              className={`size-2 rounded-full ${apart ? "bg-bad" : "bg-accent"}`}
            />
            {apart ? "Not connected" : "Connected"}
          </span>
        )}
      </header>
      <div className="grid gap-2.5 px-4 pt-3 pb-4">
        {alert && (
          <p role="alert" className="text-[13px] text-bad">
            {alert}
          </p>
        )}
        {apart ? (
          <button
            type="button"
            className={`${plainButton} w-full py-2`}
            onClick={() => void connect()}
          >
            Try again
          </button>
        ) : (
          <button
            type="button"
            className={`${plainButton} w-full py-2`}
            disabled={link === "checking" || !url || cannot || sending !== "no"}
            onClick={() => void send(url ?? "")}
          >
            {sending === "done" ? "Sent to Grab" : "Send to Grab"}
          </button>
        )}
        <p role="status" className="text-[13px] text-soft empty:hidden">
          {apart
            ? "Until then, Chrome downloads files as usual."
            : cannot
              ? "This page cannot be sent. Open a web page, then try again."
              : sending === "done"
                ? "Finish in the Grab window. If Grab was closed, it opens."
                : ""}
        </p>
      </div>
      <label className="flex cursor-pointer items-center gap-3 border-line border-t px-4 py-2.5">
        <span className="flex-1">
          Let Grab catch downloads
          <small className="block text-[13px] text-soft">
            Files you download go to Grab.
          </small>
        </span>
        <input
          type="checkbox"
          role="switch"
          aria-checked={on}
          className="switch"
          checked={on}
          onChange={(event) => void toggle(event.target.checked)}
        />
      </label>
    </div>
  );
}
