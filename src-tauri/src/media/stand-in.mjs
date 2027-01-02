// Plays yt-dlp in tests: same options, same output, no website. It starts a
// child of its own, as yt-dlp starts Python, Deno and FFmpeg.
//
// Arguments: this script, a log file, then yt-dlp's arguments.
import { spawn } from "node:child_process";
import {
  appendFileSync,
  existsSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";

const [log, ...options] = process.argv.slice(2);
const after = (name) => options[options.indexOf(name) + 1];
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const say = (line) => process.stdout.write(`${line}\n`);
const fail = (line) => {
  process.stderr.write(`ERROR: ${line}\n`);
  process.exit(1);
};

// Beats until it is killed, so that a test can see whether it still lives.
const beat = () =>
  spawn(
    process.execPath,
    [
      "-e",
      `setInterval(() => require("fs").appendFileSync(${JSON.stringify(`${log}.beat`)}, "."), 20)`,
    ],
    { stdio: "ignore" },
  );

const lookingUp = options.includes("-J");
const mode = lookingUp
  ? new URL(options.at(-1)).searchParams.get("m")
  : JSON.parse(readFileSync(after("--load-info-json"), "utf8")).mode;
const runs = existsSync(log) ? readFileSync(log, "utf8") : "";
appendFileSync(log, lookingUp ? "lookup\n" : "download\n");

// Signed in: keeps what the cookie file held and where it was, and writes to it
// at the end as yt-dlp does.
const signedIn = options.includes("--cookies");
if (signedIn === options.includes("--no-cookies")) fail("cookies unsettled");
if (signedIn) {
  const file = after("--cookies");
  appendFileSync(`${log}.cookies`, `${file}\n${readFileSync(file, "utf8")}`);
  appendFileSync(file, "# written back\r\n");
}

if (lookingUp) {
  // A helper that names a cookie in its error, which Grab must not pass on.
  if (mode === "refused") fail("[x] 1: HTTP Error 403: SID=very-secret");
  if (mode === "private")
    fail("[x] 1: Private video. Sign in if you've been granted access");
  if (mode === "hang") {
    beat();
    await wait(60_000);
  }
  // A site with whole files only, which offers others the second time.
  const again = runs.includes("lookup");
  const whole = {
    format_id: mode === "other-format" && again ? "h264_b" : "h264_a",
    ext: "mp4",
    vcodec: "h264",
    acodec: "aac",
    filesize: mode === "other-size" && again ? 900 : 800,
  };
  const separate = [
    {
      format_id: "140",
      ext: "m4a",
      vcodec: "none",
      acodec: "mp4a.40.2",
      filesize: 400,
    },
    {
      format_id: "137",
      ext: "mp4",
      vcodec: "avc1.64",
      acodec: "none",
      width: 1280,
      height: 720,
      filesize: 800,
    },
  ];
  say(
    JSON.stringify({
      title: "A title",
      duration: 3,
      mode,
      // yt-dlp puts the cookies of a signed-in lookup in its answer.
      cookies: signedIn ? "SID=very-secret" : undefined,
      formats: (mode.startsWith("other") ? [whole] : separate).map((f) =>
        signedIn ? { ...f, cookies: "SID=very-secret" } : f,
      ),
    }),
  );
} else {
  // While it runs, the download's folder is inside the save folder, so a file
  // there with a cookie in it is noted even if it is removed later.
  const holds = (file) => readFileSync(file, "utf8").includes("very-secret");
  if (readdirSync(".").some(holds)) appendFileSync(`${log}.leaked`, "yes");
  if (mode === "fails") fail("HTTP Error 500: SID=very-secret");
  // As when the media links in an old lookup have expired.
  if (mode === "expired" && !runs.includes("download")) {
    fail("unable to download video data: HTTP Error 403: Forbidden");
  }
  const info = JSON.parse(readFileSync(after("--load-info-json"), "utf8"));
  const parts = after("-f").split("+");
  const out = after("-o").replace(
    "%(ext)s",
    options.includes("-x") ? "m4a" : "mp4",
  );
  // yt-dlp puts the format in a partial file's name only when it will join.
  const name = (id) =>
    parts.length > 1 ? `${out}.f${id}.part` : `${out}.part`;
  for (const id of parts) {
    const size = info.formats.find((f) => f.format_id === id).filesize;
    // Each format has bytes of its own, so that a mix can be seen.
    const byte = id.at(-1);
    const file = name(id);
    let done = existsSync(file) ? readFileSync(file).length : 0;
    while (done < size) {
      appendFileSync(file, Buffer.alloc(100, byte));
      done += 100;
      say(`GRAB|${id}|downloading|${done}|${size}|NA|1000`);
      if (!runs.includes("download") && mode !== "ok" && done === 200) {
        beat();
        await wait(60_000);
      }
      await wait(10);
    }
    say(`GRAB|${id}|finished|NA|${size}|NA|NA`);
  }
  if (parts.length > 1) say("GRABPP|Merger");
  writeFileSync(out, Buffer.concat(parts.map((id) => readFileSync(name(id)))));
  for (const id of parts) rmSync(name(id));
}
