const COLOURS = {
  active: "bg-accent",
  paused: "bg-paused",
  failed: "bg-bad",
};

/** The 60 parts of a file, filled where that part has arrived. */
export function Pieces({
  pieces,
  tone = "active",
}: {
  pieces: boolean[];
  tone?: keyof typeof COLOURS;
}) {
  return (
    <span className="flex h-3 gap-px">
      {pieces.map((arrived, i) => (
        <i
          // biome-ignore lint/suspicious/noArrayIndexKey: a part is its position
          key={i}
          data-arrived={arrived}
          className={`flex-1 ${arrived ? COLOURS[tone] : "bg-piece"}`}
        />
      ))}
    </span>
  );
}
