import { type ReactNode, useId, useLayoutEffect, useRef } from "react";

/**
 * A modal <dialog>: Windows keeps Tab inside it, and Escape dismisses it.
 * The element marked data-initial-focus gets the keyboard first.
 */
export function Dialog({
  title,
  alert = false,
  tight = false,
  onDismiss,
  onSubmit,
  children,
  footer,
}: {
  title: string;
  alert?: boolean;
  // Less space between the parts, for a dialog with much in it.
  tight?: boolean;
  onDismiss(): void;
  onSubmit?(): void;
  children: ReactNode;
  footer: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();

  // A layout effect, so the dialog is closed while it is still on the page.
  // Closing it after React has removed it does not put the focus back.
  useLayoutEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    dialog?.querySelector<HTMLElement>("[data-initial-focus]")?.focus();
    // Closing puts the focus back where it was.
    return () => dialog?.close();
  }, []);

  return (
    <dialog
      ref={ref}
      role={alert ? "alertdialog" : undefined}
      aria-labelledby={titleId}
      aria-modal="true"
      onCancel={(event) => {
        event.preventDefault();
        onDismiss();
      }}
      // The browser can close it without asking, on a second Escape.
      onClose={(event) => {
        if (!event.currentTarget.open) onDismiss();
      }}
      // The buttons stay in view; only the part above them scrolls. `open:flex`,
      // because plain `flex` would also show a closed dialog.
      className="m-auto max-h-[calc(100%-40px)] w-[calc(100%-40px)] max-w-[520px] flex-col overflow-hidden open:flex rounded-lg border border-line bg-panel text-ink shadow-xl backdrop:bg-scrim"
    >
      <form
        noValidate
        className="flex min-h-0 flex-col"
        onSubmit={(event) => {
          event.preventDefault();
          onSubmit?.();
        }}
      >
        <div
          className={`grid min-h-0 overflow-y-auto px-[22px] ${tight ? "gap-3 py-4" : "gap-4 py-5"}`}
        >
          <h2 id={titleId} className="font-display font-semibold text-lg">
            {title}
          </h2>
          {children}
        </div>
        <div className="flex shrink-0 justify-end gap-2 border-line border-t bg-bg px-[22px] py-3.5">
          {footer}
        </div>
      </form>
    </dialog>
  );
}
