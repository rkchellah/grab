// Which backend the screens talk to.
import { isTauri } from "@tauri-apps/api/core";
import { createTauriBackend } from "./commands";
import type { Backend } from "./contract";
import { createFakeBackend } from "./fake";

// The app always has the real one. The fake is for `npm run dev` in a browser,
// where the address picks what it holds: #running, #failed and so on. A build
// has DEV false, which leaves the fake out of it.
export const createBackend = (): Backend =>
  import.meta.env.DEV && !isTauri()
    ? createFakeBackend(window.location.hash.slice(1) || undefined)
    : createTauriBackend();
