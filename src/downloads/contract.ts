// The shapes from docs/ARCHITECTURE.md, "Contract: Rust and the screens".
// The lead changes the contract; keep this file the same as it.

export type GrabError =
  | { kind: "invalidLink" }
  | { kind: "notFound" }
  | { kind: "accessDenied" }
  | { kind: "network" }
  | { kind: "server" }
  | { kind: "diskFull"; drive: string; neededBytes: number | null }
  | { kind: "cannotWrite" }
  | { kind: "fileChanged" }
  | { kind: "fileMissing" }
  | { kind: "engine" }
  | { kind: "videoGone" }
  | { kind: "signInNeeded" }
  | { kind: "robotCheck" }
  | { kind: "liveVideo" }
  | { kind: "noVideo" }
  | { kind: "videoHelper" }
  | { kind: "nameTaken" }
  | { kind: "nameNotAllowed" }
  | { kind: "outOfDate" }
  | { kind: "unknown" };

export type Choice = "best" | "small" | "sound";

export type VideoCheck = {
  title: string;
  seconds: number | null;
  inPlaylist: boolean;
  // 1 to 3, best first. height is null for sound.
  choices: {
    choice: Choice;
    height: number | null;
    totalBytes: number | null;
  }[];
};

export type Download = {
  id: string;
  name: string;
  host: string;
  totalBytes: number | null;
  receivedBytes: number;
  canResume: boolean;
  pieces: boolean[] | null;
  video: { choice: Choice; height: number | null } | null;
  // Finished, and of a kind Rust allows to be opened: never a program.
  canOpen: boolean;
  state:
    | { status: "queued" }
    | { status: "running"; bytesPerSecond: number }
    // Both parts of a video have arrived.
    | { status: "joining" }
    | { status: "paused"; reason: "user" | "appClosed" }
    | { status: "failed"; error: GrabError }
    | { status: "finished"; finishedAt: number };
};

/** Taking up one of the running places: downloading, or joining a video. */
export const isActive = ({ state }: Download): boolean =>
  state.status === "running" || state.status === "joining";

export type LinkCheck = {
  checkId: string;
  name: string;
  takenName: string | null;
  host: string;
  totalBytes: number | null;
  canResume: boolean;
  video: VideoCheck | null;
};

export type BlockedDownload = {
  id: string;
  name: string;
  receivedBytes: number;
};

export type Update =
  | { type: "list"; downloads: Download[] }
  | {
      type: "progress";
      items: {
        id: string;
        receivedBytes: number;
        totalBytes: number | null;
        bytesPerSecond: number;
        pieces: boolean[] | null;
      }[];
    }
  | { type: "closeBlocked"; downloads: BlockedDownload[] }
  // The clipboard held one link when the window came to the front.
  | { type: "copiedLink"; link: string }
  // The Chrome extension sent a link: show the add dialog for it.
  | { type: "fromChrome"; link: string; signedIn: boolean };

// One method per command. Each rejects with a GrabError.
export type Backend = {
  watchDownloads(onUpdate: (update: Update) => void): Promise<void>;
  getSaveFolder(): Promise<string>;
  chooseSaveFolder(): Promise<string | null>;
  // fromChrome: this is the link Chrome sent, so its sign-in goes with it.
  // Never for one that was typed or pasted.
  checkLink(link: string, fromChrome?: true): Promise<LinkCheck>;
  // choice is null for a file.
  addDownload(checkId: string, choice: Choice | null): Promise<void>;
  pauseDownload(id: string): Promise<void>;
  resumeDownload(id: string): Promise<void>;
  removeDownload(id: string): Promise<void>;
  clearQueue(): Promise<{ removed: number; undoMs: number }>;
  undoClearQueue(): Promise<void>;
  clearFinished(): Promise<void>;
  showInFolder(id: string): Promise<void>;
  openDownload(id: string): Promise<void>;
  // name is without its ending, which Rust keeps.
  renameDownload(id: string, name: string): Promise<void>;
  closeApp(): Promise<void>;
};
