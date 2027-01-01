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

  // Whether focusing this would be seen without scrolling: all of a button, or
  // a good part of a row.
  const inView = (element: HTMLElement) => {
    const list = root.current?.querySelector("main")?.getBoundingClientRect();
    if (!list) return false;
    const box = element.getBoundingClientRect();
    const needed = Math.min(box.height, 20);
    return element.tagName === "BUTTON"
      ? box.top >= list.top && box.bottom <= list.bottom
      : box.bottom - list.top >= needed && list.bottom - box.top >= needed;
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
    const near = list[Math.min(was.at, list.length - 1)];
    const safe = (row: HTMLElement) =>
      row.querySelector<HTMLElement>('[data-slot="main"]') ?? row;
    // Best first. None lands on Cancel or Remove of another row: a second
    // Enter would take that one too. A row itself does nothing on Enter, so it
    // is what gets the keyboard when its row has moved out of sight.
    const wanted = [
      same?.querySelector<HTMLElement>(`[data-slot="${was.slot}"]`),
      same && safe(same),
      near && (same ? near : safe(near)),
      ...list,
    ];
    const target = list.length
      ? wanted.find((element) => element && inView(element))
      : root.current?.querySelector<HTMLElement>("main button");
    // The list must stay where the person scrolled it (BUG-0007).
    target?.focus({ preventScroll: true });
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
