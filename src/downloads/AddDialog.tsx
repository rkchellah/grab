import { useEffect, useId, useRef, useState } from "react";
import type { Backend, Choice, LinkCheck } from "./contract";
import { Dialog } from "./Dialog";
import { formatSize } from "./format";
import { Sweep } from "./Pieces";
import { mainButton, plainButton } from "./styles";
import { VideoFound } from "./VideoFound";
import { linkErrorText, toGrabError } from "./wording";

type Result =
  | { phase: "idle" }
  | { phase: "checking" }
  | { phase: "ready"; check: LinkCheck }
  | { phase: "bad"; message: string };

// A file answers sooner than this, so only a video gets the longer wait.
const LONG_WAIT = 2000;

function Checking() {
  const [long, setLong] = useState(false);
  useEffect(() => {
    const timer = window.setTimeout(() => setLong(true), LONG_WAIT);
    return () => window.clearTimeout(timer);
  }, []);

  return (
    <div role="status" className="grid gap-2">
      {long && <Sweep />}
      <p className="text-[13px] text-soft">
        {long
          ? "Looking for a video. This can take 20 seconds or more."
          : "Checking the link..."}
      </p>
    </div>
  );
}

function Found({ check }: { check: LinkCheck }) {
  const size =
    check.totalBytes === null ? "Size unknown," : formatSize(check.totalBytes);
  return (
    <div className="border-line border-y py-3">
      <p className="font-semibold [overflow-wrap:anywhere]">{check.name}</p>
      <p className="mt-0.5 text-[13px] text-soft">
        {size} from {check.host}
      </p>
      {!check.canResume && (
        <p className="mt-2">
          This server does not support pausing. If the download stops, it has to
          start again.
        </p>
      )}
      {check.takenName !== null && (
        <p className="mt-2">
          You already have {check.takenName} in this folder, so this one gets a
          number.
        </p>
      )}
    </div>
  );
}

export function AddDialog({
  backend,
  onDismiss,
}: {
  backend: Backend;
  onDismiss(): void;
}) {
  const [link, setLink] = useState("");
  const [result, setResult] = useState<Result>({ phase: "idle" });
  const [folder, setFolder] = useState("");
  const [folderProblem, setFolderProblem] = useState("");
  const [adding, setAdding] = useState(false);
  // What to save of a video. Null until one is picked: then the first.
  const [picked, setPicked] = useState<Choice | null>(null);
  // The link in the box now. Anything that waited must use this one.
  const current = useRef("");
  // Only the newest check may answer.
  const latest = useRef(0);
  const pasted = useRef(false);
  const linkId = useId();
  const errorId = useId();

  useEffect(() => {
    backend.getSaveFolder().then(setFolder, (reason) => {
      setFolderProblem(linkErrorText(toGrabError(reason)));
    });
  }, [backend]);

  async function check(value: string) {
    if (!value.trim()) return;
    const mine = ++latest.current;
    setResult({ phase: "checking" });
    try {
      const found = await backend.checkLink(value.trim());
      if (mine === latest.current) setResult({ phase: "ready", check: found });
    } catch (reason) {
      if (mine === latest.current)
        setResult({
          phase: "bad",
          message: linkErrorText(toGrabError(reason)),
        });
    }
  }

  const found = result.phase === "ready" ? result.check : null;
  const choices = found?.video?.choices;
  const choice = (choices?.find((o) => o.choice === picked) ?? choices?.[0])
    ?.choice;

  async function add(checkId: string) {
    setAdding(true);
    try {
      await backend.addDownload(checkId, choice ?? null);
      onDismiss();
    } catch (reason) {
      const error = toGrabError(reason);
      // The check has expired, so make a new one.
      if (error.kind === "outOfDate") void check(current.current);
      else setResult({ phase: "bad", message: linkErrorText(error) });
      setAdding(false);
    }
  }

  async function changeFolder() {
    try {
      const chosen = await backend.chooseSaveFolder();
      if (chosen === null) return;
      setFolder(chosen);
      setFolderProblem("");
      // The name it will be saved as may differ there.
      void check(current.current);
    } catch (reason) {
      setFolderProblem(linkErrorText(toGrabError(reason)));
    }
  }

  const bad = result.phase === "bad";

  // Download a checked link, or check the one in the box.
  function submit() {
    if (result.phase === "ready") {
      if (!adding) void add(result.check.checkId);
    } else if (result.phase !== "checking") void check(link);
  }

  return (
    <Dialog
      title="Add download"
      onDismiss={onDismiss}
      onSubmit={submit}
      tight={!!found?.video}
      footer={
        <>
          <button
            type="button"
            data-dismiss
            className={plainButton}
            onClick={onDismiss}
          >
            Close
          </button>
          <button
            type="submit"
            className={mainButton}
            disabled={adding || !(result.phase === "ready" || bad)}
          >
            {bad ? "Check again" : "Download"}
          </button>
        </>
      }
    >
      <div className="grid gap-1.5">
        <label htmlFor={linkId} className="font-semibold">
          Link
        </label>
        <input
          id={linkId}
          type="url"
          data-initial-focus
          placeholder="https://"
          value={link}
          aria-invalid={bad}
          aria-describedby={bad ? errorId : undefined}
          className={`w-full rounded border bg-bg px-2.5 py-[7px] ${bad ? "border-bad" : "border-paused"}`}
          onPaste={() => {
            pasted.current = true;
          }}
          onChange={(event) => {
            const { value } = event.target;
            latest.current++;
            current.current = value;
            setLink(value);
            setResult({ phase: "idle" });
            setPicked(null);
            if (pasted.current) void check(value);
            pasted.current = false;
          }}
          // The browser ignores Enter while "Download" is still disabled.
          onKeyDown={(event) => {
            if (event.key !== "Enter") return;
            event.preventDefault();
            submit();
          }}
          // A typed link is checked on leaving the field, or with Enter.
          onBlur={(event) => {
            // Not on the way to Close: a video lookup is slow to start.
            if (event.relatedTarget?.hasAttribute("data-dismiss")) return;
            if (result.phase === "idle") void check(link);
          }}
        />
        {result.phase === "bad" && (
          <p id={errorId} role="alert" className="text-bad">
            {result.message}
          </p>
        )}
        {result.phase === "checking" && <Checking />}
      </div>
      {found &&
        (found.video ? (
          <VideoFound
            check={found}
            video={found.video}
            picked={choice}
            onPick={setPicked}
          />
        ) : (
          <Found check={found} />
        ))}
      <div className="grid gap-1.5">
        <span className="font-semibold">Save to</span>
        <div className="flex items-center gap-3">
          <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
            {folder}
          </span>
          <button
            type="button"
            className={plainButton}
            onClick={() => void changeFolder()}
          >
            Change folder
          </button>
        </div>
        {folderProblem && (
          <p role="alert" className="text-bad">
            {folderProblem}
          </p>
        )}
      </div>
    </Dialog>
  );
}
