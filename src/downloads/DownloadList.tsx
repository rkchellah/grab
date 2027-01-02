import { quietButton } from "../shared";
import type { Download } from "./contract";
import { DownloadRow, type RowActions } from "./DownloadRow";

type Status = Download["state"]["status"];

const finishedAt = ({ state }: Download) =>
  state.status === "finished" ? state.finishedAt : 0;

/**
 * The newest on top. Only what is shown: the queue keeps the list's own order,
 * because the top one starts next. Sorting is stable, so of two that finished
 * at once the later one in the list stays first.
 */
const newestFirst = (rows: Download[]) =>
  [...rows].reverse().sort((a, b) => finishedAt(b) - finishedAt(a));

export function DownloadList({
  downloads,
  actions,
  onClearQueue,
  onClearFinished,
}: {
  downloads: Download[];
  actions: RowActions;
  onClearQueue(): void;
  onClearFinished(): void;
}) {
  const group = (
    title: string,
    statuses: Status[],
    clear?: { label: string; run(): void },
  ) => {
    const inList = downloads.filter((d) => statuses.includes(d.state.status));
    const rows = statuses.includes("queued") ? inList : newestFirst(inList);
    if (rows.length === 0) return null;
    return (
      <section className="group/group">
        <div className="flex min-h-[42px] items-center justify-between pt-3.5 pr-3 pb-1 pl-5">
          <h2 className="font-semibold text-[13px] text-soft">{title}</h2>
          {clear && (
            <button type="button" className={quietButton} onClick={clear.run}>
              {clear.label}
            </button>
          )}
        </div>
        <ul>
          {rows.map((download) => (
            <DownloadRow
              key={download.id}
              download={download}
              actions={actions}
            />
          ))}
        </ul>
      </section>
    );
  };

  const unfinished: Status[] = ["running", "joining", "paused", "failed"];
  const stopped = downloads
    .filter((d) => unfinished.includes(d.state.status))
    .every((d) => d.state.status === "failed");

  return (
    <>
      {group(stopped ? "Did not finish" : "Downloading", unfinished)}
      {group("Queued", ["queued"], { label: "Clear queue", run: onClearQueue })}
      {group("Finished", ["finished"], {
        label: "Clear list",
        run: onClearFinished,
      })}
    </>
  );
}
