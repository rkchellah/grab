const COLOURS = {
  active: "bg-accent",
  paused: "bg-paused",
  failed: "bg-bad",
};

// With Windows high contrast on, backgrounds are replaced and the parts would
// vanish (BUG-0011), so they are given that mode's own colours.
const ARRIVED = "forced-colors:bg-[CanvasText]";
// Only a thin line, so that a part not yet here cannot pass for one that is.
const MISSING =
  "forced-colors:bg-[Canvas] forced-colors:border-b-2 forced-colors:border-[GrayText]";
const KEEP = "forced-color-adjust-none";

/** The 60 parts of a file, filled where that part has arrived. */
export function Pieces({
  pieces,
  tone = "active",
}: {
  pieces: boolean[];
  tone?: keyof typeof COLOURS;
}) {
  return (
    <span className={`flex h-3 gap-px ${KEEP}`}>
      {pieces.map((arrived, i) => (
        <i
          // biome-ignore lint/suspicious/noArrayIndexKey: a part is its position
          key={i}
          data-arrived={arrived}
          className={`flex-1 ${arrived ? `${COLOURS[tone]} ${ARRIVED}` : `bg-piece ${MISSING}`}`}
        />
      ))}
    </span>
  );
}

/** The bar while there is nothing to count: a wave along the parts. */
export function Sweep() {
  return (
    <div className={`sweep flex h-3 gap-px ${KEEP}`} aria-hidden="true">
      {PARTS.map((part) => (
        <i key={part} className={`flex-1 bg-piece ${MISSING}`} />
      ))}
    </div>
  );
}

const PARTS = Array.from({ length: 60 }, (_, i) => i);
