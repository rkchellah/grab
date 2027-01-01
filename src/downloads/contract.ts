// The shapes from docs/ARCHITECTURE.md, "Contract: Rust and the screens".
// The lead changes the contract; keep this file the same as it.

export type GrabError =
  | { kind: "invalidLink" }
  | { kind: "webPage" }
  | { kind: "notFound" }
  | { kind: "accessDenied" }
  | { kind: "network" }
  | { kind: "server" }
  | { kind: "diskFull"; drive: string; neededBytes: number | null }
  | { kind: "cannotWrite" }
  | { kind: "fileChanged" }
  | { kind: "fileMissing" }
  | { kind: "engine" }
  | { kind: "outOfDate" }
  | { kind: "unknown" };

export type Download = {
  id: string;
  name: string;
  host: string;
  totalBytes: number | null;
  receivedBytes: number;
  canResume: boolean;
  pieces: boolean[] | null;
  state:
    | { status: "queued" }
    | { status: "running"; bytesPerSecond: number }
    | { status: "paused"; reason: "user" | "appClosed" }
    | { status: "failed"; error: GrabError }
    | { status: "finished"; finishedAt: number };
};

export type LinkCheck = {
  checkId: string;
  name: string;
  takenName: string | null;
  host: string;
  totalBytes: number | null;
  canResume: boolean;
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
  | { type: "closeBlocked"; downloads: BlockedDownload[] };

// One method per command. Each rejects with a GrabError.
export type Backend = {
  watchDownloads(onUpdate: (update: Update) => void): Promise<void>;
  getSaveFolder(): Promise<string>;
  chooseSaveFolder(): Promise<string | null>;
  checkLink(link: string): Promise<LinkCheck>;
  addDownload(checkId: string): Promise<void>;
  pauseDownload(id: string): Promise<void>;
  resumeDownload(id: string): Promise<void>;
  removeDownload(id: string): Promise<void>;
  clearQueue(): Promise<{ removed: number; undoMs: number }>;
  undoClearQueue(): Promise<void>;
  clearFinished(): Promise<void>;
  showInFolder(id: string): Promise<void>;
  closeApp(): Promise<void>;
};
