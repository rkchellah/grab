import { type ReactNode, useEffect, useState } from "react";
import { AddBar, NO_LINK } from "./AddBar";
import { AddDialog } from "./AddDialog";
import { BottomStrip } from "./BottomStrip";
import { createBackend } from "./backend";
import { CloseWarning } from "./CloseWarning";
import type { Backend, Download } from "./contract";
import { DownloadList } from "./DownloadList";
import { Empty, LoadError, Loading } from "./Placeholder";
import { RemoveDialog } from "./RemoveDialog";
import { RenameDialog } from "./RenameDialog";
import { Summary } from "./Summary";
import { useDownloads } from "./useDownloads";
import { useNearbyFocus } from "./useNearbyFocus";

type Open =
  // `turn` tells two links from Chrome apart, so each gets a dialog of its own.
  | { kind: "add"; link: string; turn?: number; signedIn?: boolean }
  | { kind: "remove"; id: string }
  | { kind: "rename"; id: string }
  | null;

export function DownloadsScreen({
  backend: given,
  corner,
}: {
  backend?: Backend;
  corner?: ReactNode;
}) {
  const [backend] = useState(() => given ?? createBackend());
  const view = useDownloads(backend);
  const nearby = useNearbyFocus();
  const [open, setOpen] = useState<Open>(null);

  const [folder, setFolder] = useState("");
  const close = () => setOpen(null);

  // A link sent from Chrome takes the place of whatever dialog is open.
  useEffect(() => {
    if (view.sent) setOpen({ kind: "add", ...view.sent });
  }, [view.sent]);

  // Asked again after a dialog, where the folder can be changed.
  useEffect(() => {
    if (open === null) backend.getSaveFolder().then(setFolder, () => {});
  }, [backend, open]);

  const renamed =
    open?.kind === "rename"
      ? view.downloads.find((d) => d.id === open.id)
      : undefined;

  // A download that finished while being asked about is no longer removable.
  const doomed =
    open?.kind === "remove"
      ? view.downloads.find(
          (d) => d.id === open.id && d.state.status !== "finished",
        )
      : undefined;

  function cancel(download: Download) {
    if (download.receivedBytes > 0)
      setOpen({ kind: "remove", id: download.id });
    else void view.remove(download);
  }

  return (
    <div {...nearby} className="flex h-screen flex-col overflow-hidden bg-bg">
      <AddBar
        link={view.link}
        folder={folder}
        onChange={view.setLink}
        onAdd={(link) => {
          view.setLink(NO_LINK);
          setOpen({ kind: "add", link });
        }}
      />
      <main className="min-h-0 flex-1 overflow-y-auto border-line border-t bg-panel [scrollbar-gutter:stable]">
        {view.screen === "loading" && <Loading />}
        {view.screen === "error" && <LoadError onRetry={view.reload} />}
        {view.screen === "list" &&
          (view.downloads.length === 0 ? (
            <Empty />
          ) : (
            <DownloadList
              downloads={view.downloads}
              actions={{
                pause: view.pause,
                resume: view.resume,
                show: view.show,
                open: view.open,
                rename: ({ id }) => setOpen({ kind: "rename", id }),
                cancel,
              }}
              onClearQueue={view.clearQueue}
              onClearFinished={view.clearFinished}
            />
          ))}
      </main>
      <BottomStrip
        notice={view.notice}
        undo={view.undo}
        onDismiss={view.dismiss}
        onUndo={view.undoClear}
      />
      {view.screen === "list" && (
        <Summary downloads={view.downloads} folder={folder} corner={corner} />
      )}
      {open?.kind === "add" && (
        <AddDialog
          key={open.turn ?? 0}
          backend={backend}
          link={open.link}
          fromChrome={open.turn !== undefined}
          signedIn={open.signedIn}
          note={
            open.turn
              ? `Sent from Chrome${open.signedIn ? ", with your YouTube sign-in" : ""}.`
              : undefined
          }
          onDismiss={close}
        />
      )}
      {renamed && (
        <RenameDialog backend={backend} download={renamed} onDismiss={close} />
      )}
      {doomed && (
        <RemoveDialog
          download={doomed}
          onKeep={close}
          onConfirm={() => {
            close();
            void view.remove(doomed);
          }}
        />
      )}
      {view.blocked.length > 0 && (
        <CloseWarning
          downloads={view.blocked}
          problem={view.closeProblem}
          onKeepOpen={view.keepOpen}
          onClose={view.closeApp}
        />
      )}
    </div>
  );
}
