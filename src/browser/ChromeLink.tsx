// The words at the bottom of the window that connect Chrome, and their dialogs.
import { useCallback, useEffect, useState } from "react";
import { Dialog, mainButton, plainButton } from "../shared";
import {
  type ChromeBackend,
  type ChromeStatus,
  createChromeBackend,
} from "./backend";

// While waiting for the extension's first message, Grab is asked this often.
export const ASK_EVERY_MS = 3000;

const WORDS = {
  off: "Connect Chrome",
  waiting: "Waiting for Chrome",
  connected: "Chrome connected",
};
const FAILED = {
  connect: "Grab could not connect to Chrome. Try again.",
  disconnect: "Grab could not disconnect from Chrome. Try again.",
  show: "The extension folder is missing. Install Grab again.",
};

// "ask" before connecting, "steps" just after, "manage" when it all works.
type Open = "ask" | "steps" | "manage" | null;

export function ChromeLink({ backend: given }: { backend?: ChromeBackend }) {
  const [backend] = useState(() => given ?? createChromeBackend());
  const [status, setStatus] = useState<ChromeStatus | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [folder, setFolder] = useState("");
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);

  const look = useCallback(
    () => backend.chromeStatus().then(setStatus, () => {}),
    [backend],
  );

  useEffect(() => {
    void look();
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [look]);

  useEffect(() => {
    if (status !== "waiting") return;
    const timer = window.setInterval(look, ASK_EVERY_MS);
    return () => window.clearInterval(timer);
  }, [status, look]);

  useEffect(() => {
    if (open) backend.extensionFolder().then(setFolder, () => setFolder(""));
  }, [backend, open]);

  if (!status) return null;

  function show(next: Open) {
    setProblem("");
    setOpen(next);
  }

  async function change(command: () => Promise<void>, then: Open) {
    setBusy(true);
    setProblem("");
    try {
      await command();
      await look();
      setOpen(then);
    } catch {
      setProblem(then ? FAILED.connect : FAILED.disconnect);
    }
    setBusy(false);
  }

  const close = () => show(null);
  const alert = problem && (
    <p role="alert" className="text-bad">
      {problem}
    </p>
  );

  return (
    <>
      <button
        type="button"
        className={`whitespace-nowrap rounded px-2 hover:bg-hover ${status === "off" ? "text-accent" : "hover:text-ink"}`}
        onClick={() =>
          show(
            status === "off"
              ? "ask"
              : status === "waiting"
                ? "steps"
                : "manage",
          )
        }
      >
        {WORDS[status]}
      </button>
      {open === "ask" && (
        <Dialog
          title={<h2 className="font-semibold text-lg">Connect Chrome</h2>}
          onDismiss={close}
          footer={
            <>
              <button type="button" className={plainButton} onClick={close}>
                Close
              </button>
              <button
                type="button"
                data-initial-focus
                className={mainButton}
                disabled={busy}
                onClick={() =>
                  void change(() => backend.connectChrome(), "steps")
                }
              >
                Connect Chrome
              </button>
            </>
          }
        >
          <p>Send links and downloads from Chrome to Grab.</p>
          <p>
            This lets the Grab extension, and no other, talk to Grab on this
            computer.
          </p>
          {alert}
        </Dialog>
      )}
      {(open === "steps" || open === "manage") && (
        <Dialog
          title={
            <h2 className="font-semibold text-lg">
              {open === "steps" ? "Now add Grab to Chrome" : "Chrome"}
            </h2>
          }
          onDismiss={close}
          footer={
            <>
              <button
                type="button"
                className={plainButton}
                disabled={busy}
                onClick={() =>
                  void change(() => backend.disconnectChrome(), null)
                }
              >
                Disconnect
              </button>
              <button
                type="button"
                data-initial-focus
                className={plainButton}
                onClick={close}
              >
                Done
              </button>
            </>
          }
        >
          <p>
            {open === "steps" ? "Do this once." : "To add the extension again:"}
          </p>
          <ol className="grid list-decimal gap-1.5 pl-5">
            <li>
              In Chrome, type <code>chrome://extensions</code> in the address
              bar.
            </li>
            <li>
              Turn on <b>Developer mode</b>.
            </li>
            <li>
              Press <b>Load unpacked</b> and choose this folder:
              <div className="mt-1.5 flex items-center gap-3">
                <span className="min-w-0 flex-1 text-[13px] [overflow-wrap:anywhere]">
                  {folder}
                </span>
                <button
                  type="button"
                  className={plainButton}
                  onClick={() =>
                    void backend
                      .showExtensionFolder()
                      .catch(() => setProblem(FAILED.show))
                  }
                >
                  Show folder
                </button>
              </div>
            </li>
            <li>
              Click the Grab icon in Chrome. If you do not see it, click the
              puzzle piece first.
            </li>
          </ol>
          {open === "manage" && (
            <p className="text-[13px] text-soft">
              Disconnect stops Chrome from talking to Grab. It removes what
              Connect Chrome added to Windows.
            </p>
          )}
          {alert}
        </Dialog>
      )}
    </>
  );
}
