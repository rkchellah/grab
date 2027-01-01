import { type Download, isActive } from "./contract";
import { formatSpeed } from "./format";
import { mainButton } from "./styles";

/** The heading above the list: what is happening, and Add download. */
export function Summary({
  downloads,
  onAdd,
}: {
  downloads: Download[];
  onAdd(): void;
}) {
  let speed = 0;
  let running = 0;
  for (const download of downloads) {
    const { state } = download;
    if (!isActive(download)) continue;
    running++;
    if (state.status === "running") speed += state.bytesPerSecond;
  }
  const counts = (["paused", "failed", "queued"] as const).flatMap((status) => {
    const n = downloads.filter((d) => d.state.status === status).length;
    return n ? `${n} ${status}` : [];
  });
  const heading = running
    ? `${running} downloading`
    : (counts.shift() ?? "All finished");
  const detail = [speed ? `${formatSpeed(speed)} in total` : "", ...counts]
    .filter(Boolean)
    .join(", ");

  return (
    <header className="flex items-center justify-between gap-4 px-5 pt-3.5 pb-[18px]">
      <div>
        <h1 className="font-display font-semibold text-[22px] leading-tight">
          {heading}
        </h1>
        {detail && <p className="text-soft tabular-nums">{detail}</p>}
      </div>
      <button type="button" className={mainButton} onClick={onAdd}>
        Add download
      </button>
    </header>
  );
}
