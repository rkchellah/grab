// The box at the top: paste a link and press Enter.
import { useEffect, useRef } from "react";
import { barButton, iconButton } from "../shared";
import { Icon } from "./Icon";

export type BarLink = { text: string; copied: boolean };

export const NO_LINK: BarLink = { text: "", copied: false };

/** The name of the save folder alone, without the path to it. */
export const folderName = (folder: string): string =>
  folder.split("\\").filter(Boolean).pop() ?? "";

export function AddBar({
  link,
  folder,
  onChange,
  onAdd,
}: {
  link: BarLink;
  folder: string;
  onChange(link: BarLink): void;
  onAdd(link: string): void;
}) {
  const box = useRef<HTMLInputElement>(null);

  // On opening, and when a copied link arrives, Enter should be all it takes.
  // Only if nothing else has the keyboard.
  useEffect(() => {
    if (link.text && !link.copied) return;
    if (document.activeElement === document.body) box.current?.focus();
  }, [link]);

  const name = folderName(folder);

  return (
    <form
      noValidate
      // Compact in a small window. The insets line up with the rows below.
      className="flex shrink-0 items-center gap-2 bg-bg py-2.5 pr-6 pl-5 max-[800px]:py-2 max-[800px]:text-[13px]"
      onSubmit={(event) => {
        event.preventDefault();
        if (link.text.trim()) onAdd(link.text.trim());
        else box.current?.focus();
      }}
    >
      <div className="field flex h-9 min-w-0 max-w-[clamp(440px,calc(80vw-200px),520px)] flex-1 items-center gap-2 rounded border border-edge bg-panel pr-1.5 pl-3 text-soft hover:border-soft max-[800px]:h-8">
        <Icon name="link" />
        <input
          ref={box}
          type="url"
          aria-label="Link to download"
          placeholder="Paste a link to a video or a file"
          className="min-w-0 flex-1 self-stretch bg-transparent text-ink outline-none focus-visible:outline-none"
          value={link.text}
          onChange={(event) =>
            onChange({ text: event.target.value, copied: false })
          }
        />
        {link.copied && (
          <span role="status" className="whitespace-nowrap text-soft text-xs">
            From your clipboard
          </span>
        )}
        {link.text && (
          <button
            type="button"
            title="Clear"
            aria-label="Clear the link"
            className={`${iconButton} size-6`}
            onClick={() => {
              onChange(NO_LINK);
              box.current?.focus();
            }}
          >
            <Icon name="cross" />
          </button>
        )}
      </div>
      <button type="submit" className={barButton}>
        Add
      </button>
      {name && (
        <span
          title={folder}
          className="ml-auto min-w-0 truncate text-[13px] text-soft max-[800px]:hidden"
        >
          Saving to {name}
        </span>
      )}
    </form>
  );
}
