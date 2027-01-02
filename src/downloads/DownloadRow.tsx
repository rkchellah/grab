import { iconButton, quietButton, rowButton } from "../shared";
import type { Download } from "./contract";
import {
  formatFinished,
  formatSize,
  formatSpeed,
  formatTimeLeft,
} from "./format";
import { Icon, type IconName } from "./Icon";
import { Pieces, Sweep } from "./Pieces";
import { failureText } from "./wording";

export type RowActions = {
  pause(download: Download): void;
  resume(download: Download): void;
  cancel(download: Download): void;
  show(download: Download): void;
  open(download: Download): void;
  rename(download: Download): void;
};

const NO_PARTS = new Array<boolean>(60).fill(false);

function quality({ video }: Download): string {
  if (!video) return "";
  if (video.choice === "sound") return "sound only";
  return video.height === null ? "" : `${video.height}p`;
}

const joined = (parts: string[]) => parts.filter(Boolean).join(" \u00b7 ");

function secondLine(download: Download): string {
  const { state, canResume, host, totalBytes, receivedBytes } = download;
  if (state.status === "finished")
    return joined([
      formatFinished(state.finishedAt),
      formatSize(totalBytes ?? receivedBytes),
      quality(download),
    ]);
  if (state.status !== "paused" || state.reason !== "appClosed")
    return joined([host, quality(download)]);
  return canResume
    ? "Grab was closed before this finished"
    : "Grab was closed. Starts again from zero";
}

/** What is under the bar: how much has arrived, and what is happening. */
function underBar(download: Download): [string, string] {
  const { state, totalBytes, receivedBytes } = download;
  const got =
    totalBytes === null
      ? `${formatSize(receivedBytes)} so far, size unknown`
      : `${formatSize(receivedBytes)} of ${formatSize(totalBytes)}`;

  switch (state.status) {
    case "queued":
      return [
        totalBytes === null ? "Size unknown" : formatSize(totalBytes),
        "Waiting its turn",
      ];
    case "joining":
      return ["Finishing...", "Almost done"];
    case "paused":
      return [got, "Paused"];
    case "failed":
      return [got, "Stopped"];
    case "finished":
      return [got, ""];
    case "running": {
      const speed = state.bytesPerSecond;
      const left =
        totalBytes !== null && speed > 0
          ? formatTimeLeft((totalBytes - receivedBytes) / speed)
          : "";
      return [got, joined([left, formatSpeed(speed)])];
    }
  }
}

function Progress({ download }: { download: Download }) {
  const { state, totalBytes, receivedBytes, pieces, name } = download;
  const [left, right] = underBar(download);

  // Rounded down, so 100% means every byte is here.
  const percent =
    totalBytes !== null && totalBytes > 0
      ? Math.floor((receivedBytes * 100) / totalBytes)
      : undefined;
  return (
    <>
      <div
        role="progressbar"
        aria-label={name}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={state.status === "joining" ? undefined : percent}
      >
        {state.status === "joining" ? (
          <Sweep />
        ) : (
          <Pieces
            pieces={pieces ?? NO_PARTS}
            tone={
              state.status === "paused" || state.status === "failed"
                ? state.status
                : "active"
            }
          />
        )}
      </div>
      <div className="mt-[5px] flex justify-between gap-3 whitespace-nowrap text-[13px] text-soft tabular-nums">
        <span className="truncate">{left}</span>
        <span>{right}</span>
      </div>
    </>
  );
}

// One boxed button for what is most likely wanted, plain words for the rest,
// and a cross, always last, to be rid of the row. Keys name the slot, so the
// focused button stays put when Pause becomes Resume.
function Actions({
  download,
  actions,
}: {
  download: Download;
  actions: RowActions;
}) {
  const { status } = download.state;
  const button = (
    slot: string,
    label: string,
    act: (download: Download) => void,
    icon?: IconName,
  ) => (
    <button
      key={slot}
      type="button"
      data-slot={slot}
      className={icon ? rowButton : quietButton}
      aria-label={`${label}: ${download.name}`}
      onClick={() => act(download)}
    >
      {icon && <Icon name={icon} />}
      {label}
    </button>
  );

  if (status === "finished")
    return [
      download.canOpen && button("main", "Open", actions.open, "open"),
      download.canOpen
        ? button("show", "Show in folder", actions.show)
        : button("main", "Show in folder", actions.show, "folder"),
      button("rename", "Rename", actions.rename),
    ];
  const remove = status === "failed" ? "Remove" : "Cancel";
  return [
    status === "running" &&
      download.canResume &&
      button("main", "Pause", actions.pause, "pause"),
    status === "paused" && button("main", "Resume", actions.resume, "resume"),
    status === "failed" && button("main", "Retry", actions.resume, "retry"),
    <button
      key="end"
      type="button"
      data-slot="end"
      title={remove}
      className={`${iconButton} ml-1.5 size-[30px]`}
      aria-label={`${remove}: ${download.name}`}
      onClick={() => actions.cancel(download)}
    >
      <Icon name="cross" />
    </button>,
  ];
}

export function DownloadRow({
  download,
  actions,
}: {
  download: Download;
  actions: RowActions;
}) {
  const { state, name } = download;
  const done = state.status === "finished";
  return (
    <li
      data-row={download.id}
      // Takes the keyboard when a row has no safe button to give it to.
      tabIndex={-1}
      className="grid grid-cols-[minmax(0,1fr)_minmax(0,300px)_248px] items-center gap-x-5 border-line border-b py-2.5 pr-3 pl-5 group-last/group:last:border-b-0 focus-visible:-outline-offset-2 max-[800px]:grid-cols-[minmax(0,1fr)_auto] max-[800px]:gap-x-3 max-[800px]:gap-y-1.5"
    >
      <div
        className={`min-w-0 max-[800px]:col-span-1 max-[800px]:col-start-1 max-[800px]:row-start-1 ${done ? "col-span-2" : ""}`}
      >
        <div className="truncate font-semibold" title={name}>
          {name}
        </div>
        <div className="truncate text-[13px] text-soft">
          {secondLine(download)}
        </div>
      </div>
      {!done && (
        <div className="min-w-0 max-[800px]:col-span-2 max-[800px]:row-start-2">
          <Progress download={download} />
        </div>
      )}
      <div className="flex items-center justify-end gap-1 max-[800px]:col-start-2 max-[800px]:row-start-1">
        <Actions download={download} actions={actions} />
      </div>
      {state.status === "failed" && (
        <p className="col-span-full mt-2 rounded bg-bad-bg px-3 py-[7px] text-bad">
          {failureText(download, state.error)}
        </p>
      )}
    </li>
  );
}
