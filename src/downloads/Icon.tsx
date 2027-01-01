// The few small pictures on buttons, drawn on a 16 by 16 grid.
const PATHS = {
  pause: "M5 3v10M11 3v10",
  resume: "M5 3l8 5-8 5z",
  retry: "M13 8a5 5 0 1 1-1.6-3.7M13 2v3h-3",
  open: "M9 3h4v4M13 3L7 9M11 10v3H3V5h3",
  folder: "M2 4h4l1.5 2H14v7H2z",
  link: "M7 9a3 3 0 0 0 4.2 0l2-2a3 3 0 0 0-4.2-4.2l-.8.8M9 7a3 3 0 0 0-4.2 0l-2 2A3 3 0 0 0 7 13.2l.8-.8",
  cross: "M4 4l8 8M12 4l-8 8",
};

export type IconName = keyof typeof PATHS;

export function Icon({ name }: { name: IconName }) {
  return (
    <svg
      viewBox="0 0 16 16"
      aria-hidden="true"
      className="size-3.5 shrink-0 fill-none stroke-[1.6] stroke-current [stroke-linecap:round] [stroke-linejoin:round]"
    >
      <path d={PATHS[name]} />
    </svg>
  );
}
