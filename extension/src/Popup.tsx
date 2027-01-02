import { useEffect, useState } from "react";
import { plainButton } from "../../src/shared";
import { catching } from "./catch";
import { ask, onWeb } from "./host";
import { Switch } from "./Switch";
import { SIGN_IN, sendLink, signingIn } from "./signin";
import { Warning } from "./Warning";
import { menuProblems, NOT_CONNECTED, sendProblem } from "./wording";

const DOWNLOADS = { permissions: ["downloads"] };
const REFUSED = "Chrome did not give permission, so downloads stay in Chrome.";
const NO_SIGN_IN =
  "Chrome did not give permission, so the YouTube sign-in stays off.";

type Link = "checking" | "connected" | "apart";

export function Popup() {
  const [link, setLink] = useState<Link>("checking");
  const [url, setUrl] = useState<string | null>(null);
  const [sending, setSending] = useState<"no" | "now" | "done">("no");
  const [problem, setProblem] = useState("");
  const [on, setOn] = useState(false);
  const [signin, setSignin] = useState(false);
  const [warning, setWarning] = useState(false);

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
    void signingIn().then(setSignin);
    // What went wrong with the right-click menu, shown once.
    void chrome.storage.local.get("menuProblem").then(({ menuProblem }) => {
      if (typeof menuProblem !== "string") return;
      if (menuProblem in menuProblems)
        setProblem(menuProblems[menuProblem as keyof typeof menuProblems]);
      void chrome.storage.local.remove("menuProblem");
      void chrome.action.setBadgeText({ text: "" });
    });
  }, []);

  async function send(page: string) {
    setSending("now");
    setProblem("");
    const answer = await sendLink(page);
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

  async function toggleSignin(wanted: boolean) {
    setProblem("");
    if (wanted) return setWarning(true);
    setSignin(false);
    await chrome.storage.local.set({ signin: false });
    await chrome.permissions.remove(SIGN_IN);
  }

  async function turnOn() {
    // Asked first, with no wait before it: Chrome allows it only in the click.
    const asked = chrome.permissions.request(SIGN_IN).catch(() => false);
    setWarning(false);
    const given = await asked;
    if (given) await chrome.storage.local.set({ signin: true });
    else setProblem(NO_SIGN_IN);
    setSignin(given);
  }

  const apart = link === "apart";
  const cannot = url !== null && !onWeb(url);
  const alert = apart ? NOT_CONNECTED : problem;

  if (warning)
    return (
      <Warning
        onCancel={() => setWarning(false)}
        onTurnOn={() => void turnOn()}
      />
    );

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
      <Switch
        name="Let Grab catch downloads"
        what="Files you download go to Grab."
        on={on}
        onChange={(wanted) => void toggle(wanted)}
      />
      <Switch
        name="Use my YouTube sign-in"
        what="For videos YouTube keeps from strangers."
        on={signin}
        onChange={(wanted) => void toggleSignin(wanted)}
      />
    </div>
  );
}
