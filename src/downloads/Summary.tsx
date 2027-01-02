import type { ReactNode } from "react";
import { folderName } from "./AddBar";
import { type Download, isActive } from "./contract";
import { formatSpeed } from "./format";

/** The line under the list: what is happening now. */
export function Summary({
  downloads,
  folder,
  corner,
}: {
  downloads: Download[];
  folder: string;
  // What another part of Grab puts at the right-hand end.
  corner?: ReactNode;
}) {
  let speed = 0;
  let running = 0;
  for (const download of downloads) {
    const { state } = download;
    if (!isActive(download)) continue;
    running++;
    if (state.status === "running") speed += state.bytesPerSecond;
  }
  const count = (status: Download["state"]["status"], words: string) => {
    const n = downloads.filter((d) => d.state.status === status).length;
    return n ? `${n} ${words}` : "";
  };
  const line = [
    running ? `${running} downloading` : "",
    count("paused", "paused"),
    count("failed", "did not finish"),
    count("queued", "waiting"),
    speed ? formatSpeed(speed) : "",
  ]
    .filter(Boolean)
    .join(" \u00b7 ");

  const name = folderName(folder);
  return (
    <div
      // With nothing to show, it appears only where the window is narrow.
      className={`flex shrink-0 items-center justify-between gap-4 border-line border-t bg-bg px-5 py-[5px] text-[13px] text-soft tabular-nums ${line || corner ? "" : "min-[801px]:hidden"}`}
    >
      <span className="min-w-0 truncate">{line}</span>
      <span className="flex min-w-0 items-center gap-4">
        {name && (
          <span title={folder} className="truncate min-[801px]:hidden">
            Saving to {name}
          </span>
        )}
        {corner}
      </span>
    </div>
  );
}
