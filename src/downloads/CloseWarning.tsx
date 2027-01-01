import type { BlockedDownload } from "./contract";
import { Dialog } from "./Dialog";
import { formatSize } from "./format";
import { dangerButton, plainButton } from "./styles";

export function CloseWarning({
  downloads,
  problem,
  onKeepOpen,
  onClose,
}: {
  downloads: BlockedDownload[];
  problem: string | null;
  onKeepOpen(): void;
  onClose(): void;
}) {
  return (
    <Dialog
      alert
      title={
        <h2 className="font-semibold text-lg">Close Grab and lose progress?</h2>
      }
      onDismiss={onKeepOpen}
      footer={
        <>
          <button
            type="button"
            data-initial-focus
            className={plainButton}
            onClick={onKeepOpen}
          >
            Keep Grab open
          </button>
          <button type="button" className={dangerButton} onClick={onClose}>
            Close anyway
          </button>
        </>
      }
    >
      <p>
        These downloads cannot be resumed. If you close Grab, their progress
        will be lost.
      </p>
      <ul className="grid max-h-[180px] gap-1.5 overflow-y-auto">
        {downloads.map((download) => (
          <li key={download.id} className="flex justify-between gap-4">
            <span className="truncate font-semibold">{download.name}</span>
            <span className="shrink-0 text-[13px] text-soft">
              {formatSize(download.receivedBytes)} so far
            </span>
          </li>
        ))}
      </ul>
      {problem !== null && (
        <p role="alert" className="text-bad">
          {problem}
        </p>
      )}
    </Dialog>
  );
}
