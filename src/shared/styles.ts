// Class names used by more than one component.
const button =
  "inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded border disabled:opacity-50";
const size = "px-3.5 py-1.5";
const plain = "border-edge bg-raised enabled:hover:bg-hover";
const main =
  "border-accent bg-accent font-semibold text-on-accent enabled:hover:border-accent-hover enabled:hover:bg-accent-hover";

export const plainButton = `${button} ${size} ${plain}`;
export const mainButton = `${button} ${size} ${main}`;
export const dangerButton = `${button} ${size} border-bad bg-bad font-semibold text-panel hover:underline`;
// Beside the link box and as high. Plain: green is for Download alone.
export const barButton = `${button} ${plain} h-9 px-5 max-[800px]:h-8 max-[800px]:px-4`;
// The one action in a row that is most likely wanted.
export const rowButton = `${button} ${plain} min-w-[92px] px-3 py-1`;

export const quietButton =
  "whitespace-nowrap rounded px-2 py-[5px] text-soft hover:bg-hover hover:text-ink";
export const iconButton =
  "grid shrink-0 place-items-center rounded text-soft hover:bg-hover hover:text-ink";

export const textBox =
  "field min-w-0 rounded border border-edge bg-panel px-2.5";
