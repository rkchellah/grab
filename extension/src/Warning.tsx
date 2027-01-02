// Shown before the YouTube switch turns on. The words are the approved ones.
import { useEffect, useId, useRef } from "react";
import { plainButton } from "../../src/shared";

export function Warning({
  onCancel,
  onTurnOn,
}: {
  onCancel(): void;
  onTurnOn(): void;
}) {
  const title = useId();
  const cancel = useRef<HTMLButtonElement>(null);
  // The safe answer has the keyboard first.
  useEffect(() => cancel.current?.focus(), []);

  return (
    <div
      role="alertdialog"
      aria-labelledby={title}
      className="grid w-80 gap-2.5 bg-panel p-4 text-ink"
    >
      <h2 id={title} className="font-display font-semibold text-base">
        Use your YouTube sign-in?
      </h2>
      <ul className="grid list-disc gap-1 pl-[18px]">
        <li>
          YouTube can block an account used this way, for a while or for good.
        </li>
        <li>A spare account is safer.</li>
        <li>It may still not work.</li>
      </ul>
      <p>
        Grab gets your YouTube sign-in from Chrome, not your password. It
        forgets it when Grab closes.
      </p>
      <p className="text-[13px] text-soft">
        Used only for YouTube links you send from Chrome. Chrome will ask your
        permission next.
      </p>
      <div className="grid grid-cols-2 gap-2">
        <button
          ref={cancel}
          type="button"
          className={plainButton}
          onClick={onCancel}
        >
          Cancel
        </button>
        <button type="button" className={plainButton} onClick={onTurnOn}>
          Turn on
        </button>
      </div>
    </div>
  );
}
