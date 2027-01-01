// Gives a finished file another name. Its ending stays, so that it cannot be
// turned into another kind of file. Rust decides which names are allowed.
import { useId, useState } from "react";
import type { Backend, Download } from "./contract";
import { Dialog } from "./Dialog";
import { mainButton, plainButton, textBox } from "./styles";
import { linkErrorText, toGrabError } from "./wording";

// The ending starts at the last dot, unless that dot comes first.
function split(name: string): [string, string] {
  const dot = name.lastIndexOf(".");
  return dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
}

export function RenameDialog({
  backend,
  download,
  onDismiss,
}: {
  backend: Backend;
  download: Download;
  onDismiss(): void;
}) {
  const [stem, ending] = split(download.name);
  const [name, setName] = useState(stem);
  const [problem, setProblem] = useState("");
  const [saving, setSaving] = useState(false);
  const errorId = useId();
  const ready = name.trim() !== "" && !problem && !saving;

  async function rename() {
    setSaving(true);
    try {
      await backend.renameDownload(download.id, name);
      onDismiss();
    } catch (reason) {
      const error = toGrabError(reason);
      // The row is gone or has changed, and the list already shows it.
      if (error.kind === "outOfDate") onDismiss();
      else setProblem(linkErrorText(error));
      setSaving(false);
    }
  }

  return (
    <Dialog
      title={<h2 className="font-semibold text-lg">Rename</h2>}
      onDismiss={onDismiss}
      onSubmit={() => {
        if (ready) void rename();
      }}
      footer={
        <>
          <button type="button" className={plainButton} onClick={onDismiss}>
            Cancel
          </button>
          <button type="submit" className={mainButton} disabled={!ready}>
            Rename
          </button>
        </>
      }
    >
      <div className="flex items-center gap-2">
        <input
          data-initial-focus
          aria-label="New name"
          aria-invalid={problem !== ""}
          aria-describedby={problem ? errorId : undefined}
          className={`${textBox} flex-1 py-[7px] ${problem ? "border-bad" : "border-edge"}`}
          value={name}
          onFocus={(event) => event.target.select()}
          onChange={(event) => {
            setName(event.target.value);
            setProblem("");
          }}
        />
        <span>{ending}</span>
      </div>
      {problem && (
        <p id={errorId} role="alert" className="text-bad">
          {problem}
        </p>
      )}
    </Dialog>
  );
}
