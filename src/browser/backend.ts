// The commands in src-tauri/src/browser/, and a stand-in for tests and for
// `npm run dev` in a browser.
import { invoke, isTauri } from "@tauri-apps/api/core";

export type ChromeStatus = "off" | "waiting" | "connected";

export type ChromeBackend = {
  chromeStatus(): Promise<ChromeStatus>;
  connectChrome(): Promise<void>;
  disconnectChrome(): Promise<void>;
  extensionFolder(): Promise<string>;
  showExtensionFolder(): Promise<void>;
};

export function createFakeChrome(start: ChromeStatus = "off"): ChromeBackend {
  let status = start;
  return {
    chromeStatus: async () => status,
    connectChrome: async () => {
      status = "waiting";
    },
    disconnectChrome: async () => {
      status = "off";
    },
    extensionFolder: async () => "C:\\Program Files\\Grab\\extension",
    showExtensionFolder: async () => {},
  };
}

const real: ChromeBackend = {
  chromeStatus: () => invoke("chrome_status"),
  connectChrome: () => invoke("connect_chrome"),
  disconnectChrome: () => invoke("disconnect_chrome"),
  extensionFolder: () => invoke("extension_folder"),
  showExtensionFolder: () => invoke("show_extension_folder"),
};

// A build has DEV false, which leaves the fake out of it.
export const createChromeBackend = (): ChromeBackend =>
  import.meta.env.DEV && !isTauri() ? createFakeChrome() : real;
