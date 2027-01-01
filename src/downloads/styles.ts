// Class names used by more than one component.
const button =
  "whitespace-nowrap rounded-[5px] border px-3.5 py-1.5 disabled:opacity-50";

export const plainButton = `${button} border-line bg-panel enabled:hover:bg-hover`;
export const mainButton = `${button} border-accent bg-accent font-semibold text-on-accent enabled:hover:border-accent-hover enabled:hover:bg-accent-hover`;
export const dangerButton = `${button} border-bad bg-bad font-semibold text-panel hover:underline`;

const link = "whitespace-nowrap rounded px-2 py-1 hover:bg-hover";

export const linkButton = `${link} text-accent`;
export const quietButton = `${link} text-soft`;
