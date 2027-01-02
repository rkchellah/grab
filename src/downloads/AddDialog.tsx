import { useEffect, useId, useRef, useState } from "react";
import {
  Dialog,
  mainButton,
  plainButton,
  quietButton,
  textBox,
} from "../shared";
import type { Backend, Choice, LinkCheck } from "./contract";
import { formatLength, formatSize } from "./format";
import { Icon } from "./Icon";
import { CannotPause, NameTaken } from "./Notes";
import { Sweep } from "./Pieces";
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

/** The heading of the dialog once the link has answered. */
function heading(check: LinkCheck) {
  const { video, host } = check;
  const size =
    check.totalBytes === null
      ? "Size unknown, from"
      : `${formatSize(check.totalBytes)} from`;
  const from = !video
    ? `${size} ${host}`
    : video.seconds === null
      ? host
      : `${host} \u00b7 ${formatLength(video.seconds)}`;
  const name = video?.title ?? check.name;
  return (
    <>
      <h2 className="line-clamp-3 font-semibold text-[17px]" title={name}>
        {name}
      </h2>
      <p className="mt-0.5 font-sans text-[13px] text-soft">{from}</p>
    </>
  );
}

export function AddDialog({
  backend,
  link: given,
  note,
  fromChrome,
  signedIn,
  onDismiss,
}: {
  backend: Backend;
  // The link from the box at the top, looked up at once.
  link: string;
  // Where the link came from, if not from the person typing it.
  note?: string;
  // Chrome sent this link: its sign-in, if it had one, is used for it.
  fromChrome?: boolean;
  signedIn?: boolean;
  onDismiss(): void;
}) {
  const [link, setLink] = useState(given);
  const [result, setResult] = useState<Result>({ phase: "idle" });
  const [folder, setFolder] = useState("");
  const [folderProblem, setFolderProblem] = useState("");
  const [adding, setAdding] = useState(false);
  // What to save of a video. Null until one is picked: then the first.
  const [picked, setPicked] = useState<Choice | null>(null);
  // The link in the box now. Anything that waited must use this one.
  const current = useRef(given);
  // Only the newest check may answer.
  const latest = useRef(0);
  const pasted = useRef(false);
  // Once the box is changed the link is the person's own, also if it ends up
  // reading the same.
  const retyped = useRef(false);
  const errorId = useId();
  const download = useRef<HTMLButtonElement>(null);

  // Once only: sites count requests, and React runs effects twice in
  // development.
  const started = useRef(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: once, on opening
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void check(given);
  }, []);

  // The link field goes once there is an answer, so Enter must land on Download.
  useEffect(() => {
    if (result.phase !== "ready") return;
    const active = document.activeElement;
    if (!active || active === document.body || active.tagName !== "BUTTON")
      download.current?.focus();
  }, [result.phase]);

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
      const url = value.trim();
      const sent = fromChrome && !retyped.current;
      const found = await (sent
        ? backend.checkLink(url, true)
        : backend.checkLink(url));
      if (mine === latest.current) setResult({ phase: "ready", check: found });
    } catch (reason) {
      if (mine === latest.current)
        setResult({
          phase: "bad",
          message: linkErrorText(
            toGrabError(reason),
            value,
            signedIn && !retyped.current,
          ),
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
      title={
        found ? (
          heading(found)
        ) : (
          <h2 className="font-semibold text-lg">Download</h2>
        )
      }
      onDismiss={onDismiss}
      onSubmit={submit}
      footer={
        <>
          <button
            type="button"
            data-dismiss
            className={plainButton}
            onClick={onDismiss}
          >
            Cancel
          </button>
          <button
            ref={download}
            type="submit"
            className={mainButton}
            disabled={adding || !(result.phase === "ready" || bad)}
          >
            {bad ? "Try again" : "Download"}
          </button>
        </>
      }
    >
      {/* It is about the link that came, not one typed over it. */}
      {note && !retyped.current && (
        <p className="text-[13px] text-soft">{note}</p>
      )}
      {!found && (
        <div className="grid gap-2">
          <input
            type="url"
            data-initial-focus
            aria-label="Link"
            value={link}
            aria-invalid={bad}
            aria-describedby={bad ? errorId : undefined}
            className={`${textBox} w-full py-[7px]`}
            onPaste={() => {
              pasted.current = true;
            }}
            onChange={(event) => {
              const { value } = event.target;
              latest.current++;
              retyped.current = true;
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
              // Not on the way to Cancel: a video lookup is slow to start.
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
      )}
      {found?.video && (
        <VideoFound
          check={found}
          video={found.video}
          picked={choice}
          onPick={setPicked}
        />
      )}
      {found && !found.video && (!found.canResume || found.takenName) && (
        <div>
          {!found.canResume && <CannotPause />}
          {found.takenName !== null && <NameTaken name={found.takenName} />}
        </div>
      )}
      <div className="grid gap-1">
        <div className="flex items-center gap-2 text-[13px] text-soft">
          <Icon name="folder" />
          <span className="sr-only">Save to</span>
          <span className="min-w-0 flex-1 [overflow-wrap:anywhere]">
            {folder}
          </span>
          <button
            type="button"
            className={quietButton}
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
