// A video that has been looked up: what it is, and what to save.
import type { Choice, LinkCheck, VideoCheck } from "./contract";
import { formatSize } from "./format";
import { CannotPause, NameTaken } from "./Notes";

type Option = VideoCheck["choices"][number];

function label(option: Option, all: Option[]): string {
  if (option.choice === "sound") return "Sound only";
  // With nothing smaller to offer, there is no "best" to speak of.
  const pictures = all.filter((o) => o.choice !== "sound").length;
  return pictures < 2
    ? "Video"
    : option.choice === "best"
      ? "Best quality"
      : "Smaller file";
}

// Picture height and size, as far as the website gave them.
function about({ height, totalBytes }: Option): string {
  const size = totalBytes === null ? "Size unknown" : formatSize(totalBytes);
  return height === null ? size : `${height}p \u00b7 ${size}`;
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
  // Rust shortens a long name and does not say so. A name much shorter than
  // the title it came from was shortened.
  // Rust shortens a long name and does not say so. A name much shorter than
  // the title it came from was shortened.
  const stem = check.name.replace(/\.[^.]*$/, "");
  const shortened = video.title.length - stem.length > 20;
  // The name, and so the number it got, is for the first choice.
  const numbered =
    check.takenName !== null && picked === video.choices[0]?.choice;

  return (
    <>
      {(shortened || video.inPlaylist || !check.canResume || numbered) && (
        <div>
          {shortened && (
            <p className="mt-2 first:mt-0">
              The title is very long, so the file name will be shortened.
            </p>
          )}
          {video.inPlaylist && (
            <p className="mt-2 first:mt-0">
              This link is part of a playlist. Grab will download only this
              video.
            </p>
          )}
          {!check.canResume && <CannotPause />}
          {numbered && check.takenName !== null && (
            <NameTaken name={check.takenName} />
          )}
        </div>
      )}
      <fieldset className="grid min-w-0 gap-1">
        <legend className="sr-only">What to save</legend>
        {video.choices.map((option) => (
          <label
            key={option.choice}
            className="flex cursor-pointer items-center gap-2.5 rounded-[5px] border border-line px-3 py-[7px] has-checked:border-ink has-checked:bg-hover has-checked:font-semibold"
          >
            <input
              type="radio"
              name="choice"
              className="m-0 size-[15px] accent-ink"
              checked={option.choice === picked}
              onChange={() => onPick(option.choice)}
            />
            <span className="flex-1">{label(option, video.choices)}</span>
            <span className="font-normal text-[13px] text-soft">
              {about(option)}
            </span>
          </label>
        ))}
      </fieldset>
    </>
  );
}
