// Stands in for the Rust side in tests and in `npm run dev` in a browser. The
// scene picks what it holds: running, failed and so on.
import type {
  Backend,
  Choice,
  Download,
  GrabError,
  LinkCheck,
  Update,
  VideoCheck,
} from "./contract";

const MB = 1024 * 1024;
const GB = 1024 * MB;
const PACE = [1.1, 0.8, 1.25, 0.9, 1, 0.75, 1.3, 0.9];

// Which of the 60 parts have arrived, with several connections filling it.
function pieces(done: number, connections: number): boolean[] {
  const parts = 60;
  const arrived = new Array<boolean>(parts).fill(false);
  const lanes = Array.from({ length: connections }, (_, i) => ({
    start: Math.round((i * parts) / connections),
    end: Math.round(((i + 1) * parts) / connections),
    pace: PACE[i % PACE.length] ?? 1,
    filled: 0,
  }));
  for (let left = Math.round(done * parts); left > 0; left--) {
    const [lane] = lanes
      .filter((l) => l.start + l.filled < l.end)
      .sort((a, b) => a.filled / a.pace - b.filled / b.pace);
    if (!lane) break;
    arrived[lane.start + lane.filled++] = true;
  }
  return arrived;
}

type File = {
  name: string;
  host: string;
  size: number | null;
  done: number;
  speed: number;
  connections: number;
  canResume: boolean;
  video: Download["video"];
};

// Marked as pure, so that a build which never uses the fake can drop its files.
/* @__NO_SIDE_EFFECTS__ */
const file = (
  name: string,
  host: string,
  size: number | null,
  rest: Partial<File> = {},
): File => ({
  name,
  host,
  size,
  done: 0,
  speed: 4.2 * MB,
  connections: 1,
  canResume: true,
  video: null,
  ...rest,
});

const PHOTOS = file("survey-photos-2026.zip", "files.example.org", 4.8 * GB, {
  done: 0.37,
  speed: 18.4 * MB,
  connections: 8,
});
const SETUP = file("atlas-setup-4.2.1.exe", "downloads.example.com", 312 * MB, {
  done: 0.71,
  speed: 5.7 * MB,
  connections: 5,
});
const NORESUME = file("field-recordings.iso", "mirror.example.net", 1.6 * GB, {
  done: 0.22,
  speed: 3.1 * MB,
  canResume: false,
});
const NOSIZE = file("export-latest.csv", "reports.example.com", null, {
  speed: 1.3 * MB,
  canResume: false,
});
const REPORT = file("annual-report-2026.pdf", "docs.example.org", 46 * MB);
const LONG = file(
  "regional-transport-model-inputs-and-calibration-results-final-version-2026-q4.zip",
  "data.example.org",
  920 * MB,
);

// Made-up videos. The engine fills a video's parts from the left.
/* @__NO_SIDE_EFFECTS__ */
const video = (
  name: string,
  host: string,
  size: number | null,
  height: number | null,
  rest: Partial<File> = {},
) =>
  file(name, host, size, {
    video: { choice: height === null ? "sound" : "best", height },
    ...rest,
  });

const BREAD = video(
  "Baking flat bread on a clay stove.mp4",
  "videos.example.com",
  240 * MB,
  1080,
  { done: 0.42, speed: 5.4 * MB },
);
const GARDEN = video(
  "A year in a small vegetable garden.mp4",
  "clips.example.net",
  512 * MB,
  720,
  { done: 0.68, speed: 3.9 * MB },
);
const BIRDS = video(
  "Morning birds by the lake.m4a",
  "media.example.org",
  14 * MB,
  null,
  { done: 0.55, speed: 1.2 * MB },
);

const LONG_TITLE = `How we rebuilt the old wooden footbridge over the river, part by part, ${"with notes on the timber we chose and the tools that worked, ".repeat(8)}and a list of materials`;

const joining = (source: File) => make(source, { status: "joining" }, 1);

/** What looking up a video page finds. The path picks the case. */
function lookUp(url: URL): { source: File; video: VideoCheck } {
  const has = (part: string) => url.pathname.includes(part);
  const size = (bytes: number) => (has("unknown") ? null : bytes);
  const choices: VideoCheck["choices"] = [
    { choice: "best", height: 1080, totalBytes: size(240 * MB) },
    { choice: "small", height: 480, totalBytes: size(80 * MB) },
    { choice: "sound", height: null, totalBytes: size(6 * MB) },
  ];
  const title = has("long") ? LONG_TITLE : BREAD.name.slice(0, -".mp4".length);
  return {
    source: { ...BREAD, done: 0, name: `${title.slice(0, 100)}.mp4` },
    video: {
      title,
      seconds: 754,
      inPlaylist: url.searchParams.has("list"),
      choices: has("one")
        ? choices.filter((o) => o.choice !== "small")
        : choices,
    },
  };
}

// A last part of the path that makes the lookup fail.
const VIDEO_ERRORS: Record<string, Exclude<GrabError["kind"], "diskFull">> = {
  private: "videoGone",
  signin: "signInNeeded",
  robot: "robotCheck",
  live: "liveVideo",
  novideo: "noVideo",
  helper: "videoHelper",
};

// Stands in for Rust's list of what may be opened.
const OPENS = /\.(mp4|m4a|pdf|txt|jpg|png)$/i;

let nextId = 0;

function make(source: File, state: Download["state"], done?: number): Download {
  const share = state.status === "finished" ? 1 : (done ?? source.done);
  return {
    id: `fake-${nextId++}`,
    name: source.name,
    host: source.host,
    totalBytes: source.size,
    receivedBytes:
      source.size === null ? 84.2 * MB : Math.ceil(source.size * share),
    canResume: source.canResume,
    pieces: source.size === null ? null : pieces(share, source.connections),
    video: source.video,
    canOpen: state.status === "finished" && OPENS.test(source.name),
    state,
  };
}

const running = (source: File) =>
  make(source, { status: "running", bytesPerSecond: source.speed });
const queued = (source: File) => make(source, { status: "queued" }, 0);
const paused = (source: File, reason: "user" | "appClosed") =>
  make(source, { status: "paused", reason });
const failed = (source: File, done: number, error: GrabError) =>
  make(source, { status: "failed", error }, done);

function finishedAt(
  daysAgo: number,
  hour: number,
  minute: number,
): Download["state"] {
  const date = new Date();
  date.setDate(date.getDate() - daysAgo);
  date.setHours(hour, minute, 0, 0);
  return { status: "finished", finishedAt: date.getTime() };
}

const runningList = () => [
  running(PHOTOS),
  running(SETUP),
  running(NORESUME),
  running(NOSIZE),
  queued(REPORT),
  queued(LONG),
];

const finishedList = () => [
  make(REPORT, finishedAt(0, 14, 32)),
  make(SETUP, finishedAt(0, 11, 5)),
  make(LONG, finishedAt(1, 17, 48)),
];

const togetherList = () => [
  running(PHOTOS),
  paused(SETUP, "user"),
  failed({ ...LONG, connections: 5 }, 0.31, { kind: "network" }),
  queued(REPORT),
  make(NORESUME, finishedAt(0, 11, 5)),
];

const SCENES: Record<string, () => Download[]> = {
  videos: () => [
    running(BREAD),
    running({ ...GARDEN, size: null }),
    joining({ ...GARDEN, name: "Five knots worth knowing.mp4" }),
    running(BIRDS),
  ],
  videopaused: () => [paused(BREAD, "user"), paused(GARDEN, "appClosed")],
  videofailed: () => [
    failed(BREAD, 0.42, { kind: "network" }),
    failed(GARDEN, 0, { kind: "robotCheck" }),
    failed({ ...BIRDS, canResume: false }, 0, { kind: "videoGone" }),
  ],
  videofinished: () => [
    make(BREAD, finishedAt(0, 14, 32)),
    make(BIRDS, finishedAt(0, 11, 5)),
  ],
  empty: () => [],
  copied: () => [],
  running: runningList,
  paused: () => [paused(PHOTOS, "user"), paused(SETUP, "appClosed")],
  failed: () => [
    failed(LONG, 0, { kind: "notFound" }),
    failed(PHOTOS, 0.64, { kind: "network" }),
    failed({ ...PHOTOS, name: "city-terrain-tiles.zip" }, 0.52, {
      kind: "diskFull",
      drive: "C:",
      neededBytes: 2.3 * GB,
    }),
    failed(NORESUME, 0.22, { kind: "network" }),
    failed(REPORT, 0, { kind: "accessDenied" }),
  ],
  finished: finishedList,
  together: togetherList,
};

export type FakeBackend = Backend & { send(update: Update): void };

const reject = (kind: Exclude<GrabError["kind"], "diskFull">) =>
  Promise.reject({ kind });

export function createFakeBackend(scene = "together"): FakeBackend {
  // "late" is the running list with an Undo that is always too late, and
  // "quit" is the running list with a close attempt.
  let downloads = (
    SCENES[scene] ??
    (["late", "quit"].includes(scene) ? runningList : togetherList)
  )();
  let listener: (update: Update) => void = () => {};
  let removed: Download[] = [];
  let folder = "C:\\Users\\You\\Downloads";
  let checked: Download | null = null;
  let offered: VideoCheck | null = null;

  const publish = () => listener({ type: "list", downloads: [...downloads] });

  function change(id: string, next: (d: Download) => Download | null) {
    if (!downloads.some((d) => d.id === id)) return reject("outOfDate");
    downloads = downloads.flatMap((d) => (d.id === id ? (next(d) ?? []) : d));
    publish();
    return Promise.resolve();
  }

  return {
    send: (update) => listener(update),

    watchDownloads(onUpdate) {
      listener = onUpdate;
      if (scene === "loading") return new Promise<void>(() => {});
      if (scene === "loaderror") return reject("engine");
      publish();
      if (scene === "copied")
        onUpdate({ type: "copiedLink", link: "https://example.com/a.zip" });
      if (scene === "quit") {
        onUpdate({
          type: "closeBlocked",
          downloads: downloads.filter(
            (d) => d.state.status === "running" && !d.canResume,
          ),
        });
      }
      return Promise.resolve();
    },

    getSaveFolder: () => Promise.resolve(folder),

    chooseSaveFolder() {
      folder = "D:\\Downloads";
      return Promise.resolve(folder);
    },

    checkLink(link) {
      let url: URL;
      try {
        url = new URL(link);
      } catch {
        return reject("invalidLink");
      }
      if (url.protocol !== "http:" && url.protocol !== "https:")
        return reject("invalidLink");
      if (url.pathname.includes("/old/")) return reject("notFound");
      // Never answers, so the checking state can be looked at.
      if (url.pathname.includes("slow")) return new Promise(() => {});

      let source = url.pathname.includes("field-recordings")
        ? NORESUME
        : url.pathname.includes("annual-report")
          ? REPORT
          : PHOTOS;
      let found: LinkCheck["video"] = null;
      if (/^(videos|clips)\./.test(url.host)) {
        const error = VIDEO_ERRORS[url.pathname.split("/").pop() ?? ""];
        if (error) return reject(error);
        ({ source, video: found } = lookUp(url));
      }
      const taken = source === REPORT;
      const name = taken ? "annual-report-2026 (1).pdf" : source.name;
      checked = queued({ ...source, name, host: url.host });
      offered = found;
      return Promise.resolve({
        checkId: checked.id,
        name,
        takenName: taken ? source.name : null,
        host: url.host,
        totalBytes: found
          ? (found.choices[0]?.totalBytes ?? null)
          : source.size,
        canResume: source.canResume,
        video: found,
      });
    },

    addDownload(checkId, choice: Choice | null) {
      if (checked?.id !== checkId) return reject("outOfDate");
      const option = offered?.choices.find((o) => o.choice === choice);
      downloads = [
        ...downloads,
        option
          ? {
              ...checked,
              name:
                option.choice === "sound"
                  ? checked.name.replace(/\.mp4$/, ".m4a")
                  : checked.name,
              totalBytes: option.totalBytes,
              video: { choice: option.choice, height: option.height },
            }
          : checked,
      ];
      checked = null;
      publish();
      return Promise.resolve();
    },

    pauseDownload: (id) =>
      change(id, (d) => ({
        ...d,
        state: { status: "paused", reason: "user" },
      })),

    resumeDownload: (id) =>
      change(id, (d) => ({
        ...d,
        receivedBytes: d.canResume ? d.receivedBytes : 0,
        pieces: d.canResume || !d.pieces ? d.pieces : d.pieces.map(() => false),
        state: { status: "running", bytesPerSecond: 4.2 * MB },
      })),

    removeDownload: (id) => change(id, () => null),

    clearQueue() {
      removed = downloads.filter((d) => d.state.status === "queued");
      downloads = downloads.filter((d) => d.state.status !== "queued");
      publish();
      return Promise.resolve({ removed: removed.length, undoMs: 8000 });
    },

    undoClearQueue() {
      if (scene === "late" || removed.length === 0) return reject("outOfDate");
      downloads = [...downloads, ...removed];
      removed = [];
      publish();
      return Promise.resolve();
    },

    clearFinished() {
      downloads = downloads.filter((d) => d.state.status !== "finished");
      publish();
      return Promise.resolve();
    },

    // One file is treated as moved, so the error can be looked at.
    showInFolder: (id) =>
      downloads.find((d) => d.id === id)?.name === REPORT.name
        ? reject("fileMissing")
        : Promise.resolve(),

    openDownload: (id) =>
      downloads.find((d) => d.id === id)?.name === REPORT.name
        ? reject("fileMissing")
        : Promise.resolve(),

    // "taken" and a forbidden character show the two refusals.
    renameDownload(id, name) {
      if (name === "taken") return reject("nameTaken");
      if (/[\\/:*?"<>|]/.test(name)) return reject("nameNotAllowed");
      return change(id, (d) => ({
        ...d,
        name: name + (/(?<=.)\.[^.]*$/.exec(d.name)?.[0] ?? ""),
      }));
    },

    closeApp: () => Promise.resolve(),
  };
}
