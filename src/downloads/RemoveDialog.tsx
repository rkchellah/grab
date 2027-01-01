import type { Download } from "./contract";
import { Dialog } from "./Dialog";
import { formatSize } from "./format";
import { dangerButton, plainButton } from "./styles";

/** Asked only when part of the file would be deleted. */
export function RemoveDialog({
  download,
  onKeep,
  onConfirm,
}: {
  download: Download;
  onKeep(): void;
  onConfirm(): void;
}) {
  const verb = download.state.status === "failed" ? "Remove" : "Cancel";
  return (
    <Dialog
      alert
      title={
        <h2 className="font-semibold text-lg">{`${verb} this download?`}</h2>
      }
      onDismiss={onKeep}
      footer={
        <>
          <button
            type="button"
            data-initial-focus
            className={plainButton}
            onClick={onKeep}
          >
            Keep it
          </button>
          <button type="button" className={dangerButton} onClick={onConfirm}>
            {verb} download
          </button>
        </>
      }
    >
      <p>
        The {formatSize(download.receivedBytes)} already downloaded of{" "}
        <b>{download.name}</b> will be deleted.
      </p>
    </Dialog>
  );
}
