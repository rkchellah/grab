// A video that has been looked up: what it is, and what to save.
import type { Choice, LinkCheck, VideoCheck } from "./contract";
import { formatLength, formatSize } from "./format";

type Option = VideoCheck["choices"][number];

function label(option: Option, all: Option[]): string {
  if (option.choice === "sound") return "Sound only";
  // With nothing smaller to offer, there is no "best" to speak of.
  const pictures = all.filter((o) => o.choice !== "sound").length;
  const what =
    pictures < 2
      ? "Video"
      : option.choice === "best"
        ? "Best quality"
        : "Smaller file";
  return option.height === null ? what : `${what}, ${option.height}p`;
}

export function VideoFound({
  check,
  video,
  picked,
  onPick,
}: {
  check: LinkCheck;
  video: VideoCheck;
  picked: Choice | undefined;
  onPick(choice: Choice): void;
}) {
  const stem = check.name.replace(/\.[^.]*$/, "");
  const shortened = video.title.length - stem.length > 20;
  const from =
    video.seconds === null
      ? check.host
      : `${check.host}, ${formatLength(video.seconds)} long`;
  // The name, and so the number it got, is for the first choice.
  const numbered =
    check.takenName !== null && picked === video.choices[0]?.choice;

  return (
    <>
      <div className="border-line border-y py-2">
        <p
          className="line-clamp-3 font-semibold [overflow-wrap:anywhere]"
          title={video.title}
        >
          {video.title}
        </p>
        <p className="mt-0.5 text-[13px] text-soft">{from}</p>
        {shortened && (
          <p className="mt-2">
            The title is very long, so the file name will be shortened.
          </p>
        )}
        {video.inPlaylist && (
          <p className="mt-2">
            This link is part of a playlist. Grab will download only this video.
          </p>
        )}
        {!check.canResume && (
          <p className="mt-2">
            This website does not support pausing. If the download stops, it has
            to start again.
          </p>
        )}
        {numbered && (
          <p className="mt-2">
            You already have {check.takenName} in this folder, so this one gets
            a number.
          </p>
        )}
      </div>
      <fieldset className="grid min-w-0 gap-0.5">
        <legend className="mb-[3px] font-semibold">What to save</legend>
        {video.choices.map((option) => (
          <label
            key={option.choice}
            className="flex cursor-pointer items-center gap-2.5 rounded border border-line px-2.5 py-[3px] has-checked:border-accent has-checked:bg-bg has-checked:font-semibold"
          >
            <input
              type="radio"
              name="choice"
              className="m-0 size-[15px] accent-accent"
              checked={option.choice === picked}
              onChange={() => onPick(option.choice)}
            />
            <span className="flex-1">{label(option, video.choices)}</span>
            <span className="font-normal text-[13px] text-soft">
              {option.totalBytes === null
                ? "Size unknown"
                : `About ${formatSize(option.totalBytes)}`}
            </span>
          </label>
        ))}
      </fieldset>
    </>
  );
}
