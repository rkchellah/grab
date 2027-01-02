import { useEffect, useRef } from "react";
import { plainButton } from "../shared";

const strip =
  "flex items-center justify-between gap-4 border-line border-t bg-bg py-2 pr-3 pl-5";

/** An error from a button in the list, and the Undo after Clear queue. */
export function BottomStrip({
  notice,
  undo,
  onDismiss,
  onUndo,
}: {
  notice: string | null;
  undo: { removed: number } | null;
  onDismiss(): void;
  onUndo(): void;
}) {
  const undoButton = useRef<HTMLButtonElement>(null);

  // "Clear queue" has just gone, so give the keyboard to Undo.
  useEffect(() => {
    if (undo) undoButton.current?.focus();
  }, [undo]);

  return (
    <div role="status">
      {notice !== null && (
        <div className={strip}>
          <span className="text-bad">{notice}</span>
          <button type="button" className={plainButton} onClick={onDismiss}>
            Dismiss
          </button>
        </div>
      )}
      {undo && (
        <div className={strip}>
          <span>
            {undo.removed} queued download{undo.removed > 1 ? "s" : ""} removed
          </span>
          <button
            ref={undoButton}
            type="button"
            className={plainButton}
            onClick={onUndo}
          >
            Undo
          </button>
        </div>
      )}
    </div>
  );
}
