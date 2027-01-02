// A stand-in for Chrome in the tests. One download list, one store, and a host
// that answers what the test says.
import { vi } from "vitest";

export function event<T extends unknown[]>() {
  const listeners: ((...args: T) => void)[] = [];
  return {
    addListener: (listener: (...args: T) => void) => {
      listeners.push(listener);
    },
    fire: (...args: T) => {
      for (const listener of listeners) listener(...args);
    },
    listeners,
  };
}

export const item = (change: Partial<DownloadItem> = {}): DownloadItem => ({
  id: 1,
  url: "https://example.com/old.zip",
  finalUrl: "https://cdn.example.com/file.zip",
  filename: "C:\\Users\\You\\Downloads\\file.zip",
  incognito: false,
  totalBytes: 1000,
  state: "in_progress",
  paused: false,
  canResume: false,
  danger: "safe",
  ...change,
});

export function fakeChrome({
  reply = async (): Promise<unknown> => ({ v: 1, type: "ok" }),
  stored = {} as Record<string, unknown>,
  items = [] as DownloadItem[],
  granted = true,
  cookies = [] as ChromeCookie[],
  links = [] as unknown,
} = {}) {
  const store: Record<string, unknown> = { ...stored };
  let badge = "";
  const list = new Map(items.map((one) => [one.id, { ...one }]));
  const set = (id: number, change: Partial<DownloadItem>) => {
    const one = list.get(id);
    if (one?.state !== "in_progress") throw new Error("not active");
    Object.assign(one, change);
  };
  const downloads = {
    search: vi.fn(async ({ id }: { id: number }) => {
      const one = list.get(id);
      return one ? [one] : [];
    }),
    pause: vi.fn(async (id: number) => set(id, { paused: true })),
    resume: vi.fn(async (id: number) => set(id, { paused: false })),
    cancel: vi.fn(async (id: number) => {
      const one = list.get(id);
      if (one) one.state = "interrupted";
    }),
    erase: vi.fn(async ({ id }: { id: number }) => list.delete(id)),
    onCreated: event<[DownloadItem]>(),
  };
  return {
    store,
    list,
    chrome: {
      runtime: {
        sendNativeMessage: vi.fn((_host: string, _message: object) => reply()),
        onInstalled: event<[]>(),
        onStartup: event<[]>(),
      },
      storage: {
        local: {
          get: async (key: string | null) =>
            key === null
              ? { ...store }
              : key in store
                ? { [key]: store[key] }
                : {},
          set: async (items: Record<string, unknown>) => {
            Object.assign(store, items);
          },
          remove: async (key: string) => {
            delete store[key];
          },
        },
      },
      permissions: {
        request: vi.fn(async () => granted),
        remove: vi.fn(async () => true),
        contains: vi.fn(async () => granted),
        onAdded: event<[Granted]>(),
        onRemoved: event<[Granted]>(),
      },
      downloads,
      cookies: { getAll: vi.fn(async () => cookies) },
      contextMenus: {
        create: vi.fn(),
        onClicked:
          event<
            [
              {
                menuItemId?: string | number;
                linkUrl?: string;
                srcUrl?: string;
              },
            ]
          >(),
      },
      action: {
        setBadgeText: vi.fn(async ({ text }: { text: string }) => {
          badge = text;
        }),
        getBadgeText: vi.fn(async (_: object) => badge),
        setBadgeBackgroundColor: vi.fn(async (_: { color: string }) => {}),
        setTitle: vi.fn(async (_: { title: string }) => {}),
      },
      tabs: {
        query: vi.fn(async () => [{ id: 7, url: "https://example.com/page" }]),
      },
      scripting: {
        executeScript: vi.fn(async (_: object) => [
          { result: links as unknown },
        ]),
      },
    },
  };
}
