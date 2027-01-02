// Only the calls the extension makes. Chrome's reference names them all:
// https://developer.chrome.com/docs/extensions/reference/api

type ChromeEvent<T extends unknown[]> = {
  addListener(listener: (...args: T) => void): void;
};

type DownloadItem = {
  id: number;
  url: string;
  finalUrl: string;
  /** A full local path. Empty until Chrome has chosen one. */
  filename: string;
  incognito: boolean;
  /** -1 when unknown. */
  totalBytes: number;
  state: "in_progress" | "interrupted" | "complete";
  paused: boolean;
  canResume: boolean;
  /** A DangerType. Typed loosely, as Chrome may add values. */
  danger: string;
};

type Granted = { permissions?: string[]; origins?: string[] };

type ChromeCookie = {
  name: string;
  value: string;
  domain: string;
  path: string;
  secure: boolean;
  expirationDate?: number;
};

declare const chrome: {
  runtime: {
    sendNativeMessage(host: string, message: object): Promise<unknown>;
    onInstalled: ChromeEvent<[]>;
    onStartup: ChromeEvent<[]>;
  };
  storage: {
    local: {
      get(keys: string | null): Promise<Record<string, unknown>>;
      set(items: Record<string, unknown>): Promise<void>;
      remove(key: string): Promise<void>;
    };
  };
  permissions: {
    request(permissions: Granted): Promise<boolean>;
    remove(permissions: Granted): Promise<boolean>;
    contains(permissions: Granted): Promise<boolean>;
    onAdded: ChromeEvent<[Granted]>;
    onRemoved: ChromeEvent<[Granted]>;
  };
  /** Missing until the "downloads" permission is given. */
  downloads?: {
    search(query: { id: number }): Promise<DownloadItem[]>;
    pause(id: number): Promise<void>;
    resume(id: number): Promise<void>;
    cancel(id: number): Promise<void>;
    erase(query: { id: number }): Promise<unknown>;
    onCreated: ChromeEvent<[DownloadItem]>;
  };
  /** Missing until the "cookies" permission is given. */
  cookies?: {
    getAll(query: { domain: string }): Promise<ChromeCookie[]>;
  };
  contextMenus: {
    create(item: { id: string; title: string; contexts: string[] }): void;
    onClicked: ChromeEvent<
      [{ menuItemId?: string | number; linkUrl?: string; srcUrl?: string }]
    >;
  };
  action: {
    setBadgeText(details: { text: string }): Promise<void>;
    getBadgeText(details: object): Promise<string>;
    setBadgeBackgroundColor(details: { color: string }): Promise<void>;
    setTitle(details: { title: string }): Promise<void>;
  };
  tabs: {
    query(query: {
      active: boolean;
      currentWindow: boolean;
    }): Promise<{ id?: number; url?: string }[]>;
  };
  /** In the tab's main frame and an isolated world, both Chrome's defaults. */
  scripting: {
    executeScript(injection: {
      target: { tabId: number };
      func: () => unknown;
    }): Promise<{ result?: unknown }[]>;
  };
};
