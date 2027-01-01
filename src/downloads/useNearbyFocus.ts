import {
  type FocusEvent,
  type PointerEvent,
  useLayoutEffect,
  useRef,
} from "react";

type Held = {
  element: HTMLElement;
  row: string | null;
  slot: string | null;
  // The row's place in the list, or the place of the first row after it.
  at: number;
};

/**
 * Keeps the keyboard nearby when what had it goes: a removed row, a row that
 * moves to another group, or a button above or below the list.
 */
export function useNearbyFocus() {
  const root = useRef<HTMLDivElement>(null);
  const held = useRef<Held>(null);

  const rows = () => [
    ...(root.current?.querySelectorAll<HTMLElement>("[data-row]") ?? []),
  ];

  const place = (list: HTMLElement[], element: HTMLElement) => {
    const at = list.findIndex(
      (row) =>
        row.contains(element) ||
        element.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING,
    );
    return at < 0 ? list.length : at;
  };

  useLayoutEffect(() => {
    const was = held.current;
    if (!was) return;
    const list = rows();
    if (was.element.isConnected) {
      was.at = place(list, was.element);
      return;
    }
    // Something else, such as Undo or a dialog, has the keyboard.
    if (document.activeElement !== document.body) return;
    const same = list.find((row) => row.dataset.row === was.row);
    const row = same ?? list[Math.min(was.at, list.length - 1)];
    // Never lands on Cancel or Remove of another row: a second Enter would
    // take that one too.
    const target = row
      ? ((same &&
          row.querySelector<HTMLElement>(`[data-slot="${was.slot}"]`)) ??
        row.querySelector<HTMLElement>('[data-slot="main"]') ??
        row)
      : root.current?.querySelector<HTMLElement>("main button");
    target?.focus();
  });

  return {
    ref: root,
    onFocus({ target }: FocusEvent) {
      const element = target as HTMLElement;
      if (element.closest("dialog")) return;
      held.current = {
        element,
        row: element.closest<HTMLElement>("[data-row]")?.dataset.row ?? null,
        slot: element.dataset.slot ?? null,
        at: place(rows(), element),
      };
    },
    // A click on empty space means the keyboard was let go on purpose.
    onPointerDown({ target }: PointerEvent) {
      if (!(target as Element).closest("button, input, dialog"))
        held.current = null;
    },
  };
}
