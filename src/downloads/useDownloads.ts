// Holds what the screens show, and sends the commands. No download logic.
import { useCallback, useEffect, useRef, useState } from "react";
import { type BarLink, NO_LINK } from "./AddBar";
import {
  type Backend,
  type BlockedDownload,
  type Download,
  isActive,
  type Update,
} from "./contract";
import { commandErrorText, TOO_LATE_TO_UNDO, toGrabError } from "./wording";

type Screen = "loading" | "error" | "list";

function applyProgress(
  downloads: Download[],
  items: Extract<Update, { type: "progress" }>["items"],
): Download[] {
  return downloads.map((download) => {
    const item = items.find((i) => i.id === download.id);
    if (!item || download.state.status !== "running") return download;
    const { bytesPerSecond, ...rest } = item;
    return {
      ...download,
      ...rest,
      state: { status: "running", bytesPerSecond },
    };
  });
}

export function useDownloads(backend: Backend) {
  const [screen, setScreen] = useState<Screen>("loading");
  const [downloads, setDownloads] = useState<Download[]>([]);
  const [blocked, setBlocked] = useState<BlockedDownload[]>([]);
  const [notice, setNotice] = useState<string | null>(null);
  // Shown inside the close warning, which covers the bottom strip.
  const [closeProblem, setCloseProblem] = useState<string | null>(null);
  // A new object for each Clear, even when the count is the same.
  const [undo, setUndo] = useState<{ removed: number } | null>(null);
  const [attempt, setAttempt] = useState(0);
  // What is in the box at the top.
  const [link, setLink] = useState<BarLink>(NO_LINK);
  const undoTimer = useRef<number>(undefined);
  // The last link the Chrome extension sent, and which one it was.
  const [sent, setSent] = useState<{
    link: string;
    signedIn: boolean;
    turn: number;
  } | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: a new attempt watches again
  useEffect(() => {
    let live = true;
    setScreen("loading");
    backend
      .watchDownloads((update) => {
        if (!live) return;
        if (update.type === "list") {
          setDownloads(update.downloads);
          setScreen("list");
          // The close warning only keeps downloads that are still running.
          setBlocked((before) =>
            before.filter((b) =>
              update.downloads.some((d) => d.id === b.id && isActive(d)),
            ),
          );
        } else if (update.type === "progress") {
          setDownloads((before) => applyProgress(before, update.items));
        } else if (update.type === "copiedLink") {
          // Never in place of something the person typed.
          setLink((before) =>
            before.text && !before.copied
              ? before
              : { text: update.link, copied: true },
          );
        } else if (update.type === "fromChrome") {
          const { link, signedIn } = update;
          setSent((before) => ({
            link,
            signedIn,
            turn: (before?.turn ?? 0) + 1,
          }));
        } else {
          setCloseProblem(null);
          setBlocked(update.downloads);
        }
      })
      .catch(() => {
        if (live) setScreen("error");
      });
    return () => {
      live = false;
    };
  }, [backend, attempt]);

  useEffect(() => () => window.clearTimeout(undoTimer.current), []);

  const run = useCallback(
    async (failed: string, command: () => Promise<unknown>, name?: string) => {
      try {
        await command();
      } catch (reason) {
        const error = toGrabError(reason);
        // The list is already being corrected.
        if (error.kind !== "outOfDate")
          setNotice(commandErrorText(failed, error, name));
      }
    },
    [],
  );

  const endUndo = () => {
    window.clearTimeout(undoTimer.current);
    setUndo(null);
  };

  return {
    sent,
    screen,
    downloads,
    // The amounts follow the list, so they stay current while the warning is open.
    blocked: blocked.map((b) => ({
      ...b,
      receivedBytes:
        downloads.find((d) => d.id === b.id)?.receivedBytes ?? b.receivedBytes,
    })),
    notice,
    closeProblem,
    undo,
    link,
    setLink,
    open: ({ id, name }: Download) =>
      run(`open ${name}`, () => backend.openDownload(id), name),
    reload: () => setAttempt((n) => n + 1),
    dismiss: () => setNotice(null),
    keepOpen: () => {
      setCloseProblem(null);
      setBlocked([]);
    },
    pause: ({ id, name }: Download) =>
      run(`pause ${name}`, () => backend.pauseDownload(id), name),
    resume: ({ id, name }: Download) =>
      run(`resume ${name}`, () => backend.resumeDownload(id), name),
    remove: ({ id, name }: Download) =>
      run(`remove ${name}`, () => backend.removeDownload(id), name),
    show: ({ id, name }: Download) =>
      run(`show ${name}`, () => backend.showInFolder(id), name),
    clearFinished: () => run("clear the list", () => backend.clearFinished()),
    closeApp: async () => {
      setCloseProblem(null);
      try {
        await backend.closeApp();
      } catch (reason) {
        setCloseProblem(commandErrorText("close Grab", toGrabError(reason)));
      }
    },
    clearQueue: () =>
      run("clear the queue", async () => {
        const result = await backend.clearQueue();
        // A second Clear replaces the first, which is now final.
        window.clearTimeout(undoTimer.current);
        setUndo(result.removed > 0 ? { removed: result.removed } : null);
        undoTimer.current = window.setTimeout(
          () => setUndo(null),
          result.undoMs,
        );
      }),
    undoClear: async () => {
      endUndo();
      try {
        await backend.undoClearQueue();
      } catch (reason) {
        const error = toGrabError(reason);
        setNotice(
          error.kind === "outOfDate"
            ? TOO_LATE_TO_UNDO
            : commandErrorText("undo", error),
        );
      }
    },
  };
}
