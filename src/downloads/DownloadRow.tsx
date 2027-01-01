import type { Download } from "./contract";
import {
  formatFinished,
  formatSize,
  formatSpeed,
  formatTimeLeft,
} from "./format";
import { Pieces, Sweep } from "./Pieces";
import { linkButton, quietButton } from "./styles";
import { failureText } from "./wording";

export type RowActions = {
  pause(download: Download): void;
  resume(download: Download): void;
  cancel(download: Download): void;
  show(download: Download): void;
};

const NO_PARTS = new Array<boolean>(60).fill(false);

function quality({ host, video }: Download): string {
  if (!video) return host;
  if (video.choice === "sound") return `${host}, sound only`;
  return video.height === null ? host : `${host}, ${video.height}p`;
}

function secondLine(download: Download): string {
  const { state, canResume } = download;
  if (state.status !== "paused" || state.reason !== "appClosed")
    return quality(download);
  return canResume
    ? "Grab was closed before this finished"
    : "Grab was closed. Starts again from zero";
}

function Progress({ download }: { download: Download }) {
  const { state, totalBytes, receivedBytes, pieces, name } = download;
  const plain = "text-[13px] text-soft";

  if (state.status === "queued" || state.status === "finished") {
    const size =
      totalBytes ?? (state.status === "finished" ? receivedBytes : null);
    return (
      <div className={plain}>
        {size === null ? "Size unknown" : formatSize(size)}
      </div>
    );
  }
  if (state.status === "joining") {
    return (
      <div role="progressbar" aria-label={name}>
        <Sweep />
        <div className={`mt-1.5 ${plain}`}>Joining picture and sound...</div>
      </div>
    );
  }
  if (totalBytes === null) {
    return (
      <div className={plain}>
        {formatSize(receivedBytes)} so far, total size unknown
      </div>
    );
  }
  // Rounded down, so 100% means every byte is here.
  const percent =
    totalBytes > 0 ? Math.floor((receivedBytes * 100) / totalBytes) : 0;
  return (
    <div>
      <div
        role="progressbar"
        aria-label={name}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
      >
        <Pieces
          pieces={pieces ?? NO_PARTS}
          tone={state.status === "running" ? "active" : state.status}
        />
      </div>
      <div className={`mt-1.5 flex justify-between tabular-nums ${plain}`}>
        <span>
          {formatSize(receivedBytes)} of {formatSize(totalBytes)}
        </span>
        <span>{percent}%</span>
      </div>
    </div>
  );
}

function Rate({ download }: { download: Download }) {
  const { state, totalBytes, receivedBytes } = download;
  const small = "block whitespace-nowrap text-[13px] text-soft";
  if (state.status === "finished")
    return <span className={small}>{formatFinished(state.finishedAt)}</span>;
  if (state.status === "paused") return "Paused";
  if (state.status === "failed") return "Failed";
  if (state.status === "queued") return "Queued";
  if (state.status === "joining") return "Almost done";

  const speed = state.bytesPerSecond;
  return (
    <>
      {formatSpeed(speed)}
      {totalBytes !== null && speed > 0 && (
        <span className={small}>
          {formatTimeLeft((totalBytes - receivedBytes) / speed)}
        </span>
      )}
    </>
  );
}

// Keys name the slot, so the focused button stays put when Pause becomes Resume.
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
    style = linkButton,
  ) => (
    <button
      key={slot}
      type="button"
      data-slot={slot}
      className={style}
      aria-label={`${label}: ${download.name}`}
      onClick={() => act(download)}
    >
      {label}
    </button>
  );

  if (status === "finished")
    return [button("main", "Show in folder", actions.show)];
  return [
    status === "running" &&
      download.canResume &&
      button("main", "Pause", actions.pause),
    status === "paused" && button("main", "Resume", actions.resume),
    status === "failed" && button("main", "Retry", actions.resume),
    button(
      "end",
      status === "failed" ? "Remove" : "Cancel",
      actions.cancel,
      quietButton,
    ),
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
  return (
    <li
      data-row={download.id}
      // Takes the keyboard when a row has no safe button to give it to.
      tabIndex={-1}
      className="grid grid-cols-[minmax(0,1fr)_minmax(0,300px)_128px_150px] items-center gap-x-5 border-line border-b py-[11px] pr-3 pl-5 group-last/group:last:border-b-0 focus-visible:-outline-offset-2 max-[800px]:grid-cols-[minmax(0,1fr)_140px] max-[800px]:gap-y-2"
    >
      <div className="min-w-0 max-[800px]:col-start-1 max-[800px]:row-start-1">
        <div className="truncate font-semibold" title={name}>
          {name}
        </div>
        <div className="truncate text-[13px] text-soft">
          {secondLine(download)}
        </div>
      </div>
      <div className="max-[800px]:col-start-1 max-[800px]:row-start-2">
        <Progress download={download} />
      </div>
      <div className="text-right tabular-nums max-[800px]:col-start-2 max-[800px]:row-start-2 max-[800px]:pr-2">
        <Rate download={download} />
      </div>
      <div className="flex justify-end max-[800px]:col-start-2 max-[800px]:row-start-1">
        <Actions download={download} actions={actions} />
      </div>
      {state.status === "failed" && (
        <p className="col-span-full mt-[9px] mr-2 rounded bg-bad-bg px-3 py-[7px] text-bad">
          {failureText(download, state.error)}
        </p>
      )}
    </li>
  );
}
