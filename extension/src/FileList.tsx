import { useState } from "react";
import type { Found, PageFile } from "./files";
import { type Answer, ask } from "./host";
import { fileProblem } from "./wording";

// How much of a name's end stays in sight when the row is too narrow for it.
const END = 12;

function Row({ file }: { file: PageFile }) {
  const [state, setState] = useState<"new" | "sending" | Answer>("new");
  const sent = state === "ok";
  const problem =
    state !== "new" && state !== "sending" && state !== "ok"
      ? fileProblem[state]
      : "";

  async function download() {
    if (sent || state === "sending") return;
    setState("sending");
    // Never with cookies. Grab answers "ok" once the file is on its list.
    const { url, fileName } = file;
    setState(await ask({ type: "catch", url, fileName }));
  }

  const word = sent
    ? "Sent"
    : state === "sending"
      ? "Sending…"
      : problem
        ? "Try again"
        : "Download";
  const letters = Array.from(file.name);
  const split = Math.max(letters.length - END, 0);

  return (
    <li className="py-[3px] pr-2.5 pl-4 hover:bg-hover">
      <div className="flex min-h-[30px] items-center gap-2.5">
        <span className="flex min-w-0 flex-1 whitespace-pre" title={file.name}>
          <span className="truncate">{letters.slice(0, split).join("")}</span>
          <span className="flex-none">{letters.slice(split).join("")}</span>
        </span>
        {/* One button through every state, so that the focus stays on it. */}
        <button
          type="button"
          aria-label={`${word} ${file.name}`}
          aria-disabled={sent || state === "sending"}
          className="flex-none rounded px-1.5 py-1 font-semibold text-[13px] text-accent"
          onClick={() => void download()}
        >
          {word}
        </button>
      </div>
      <span role="status" className="sr-only">
        {sent ? `Sent ${file.name}` : ""}
      </span>
      {problem && (
        <p role="alert" className="pb-1 text-[13px] text-bad">
          {problem}
        </p>
      )}
    </li>
  );
}

export function FileList({ files, more }: Found) {
  return (
    <section aria-labelledby="files">
      <h2
        id="files"
        className="flex justify-between px-4 pt-3.5 pb-1 font-semibold text-[13px] text-soft"
      >
        Files on this page
        <span className="font-normal">
          {more ? `First ${files.length}` : files.length}
        </span>
      </h2>
      <ul className="max-h-[212px] overflow-y-auto [scrollbar-width:thin]">
        {files.map((file) => (
          <Row key={file.url} file={file} />
        ))}
      </ul>
    </section>
  );
}
