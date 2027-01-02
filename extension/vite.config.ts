// Builds the folder that Chrome loads: dist-extension/ at the top of the repo.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const here = import.meta.dirname;

export default defineConfig({
  root: here,
  base: "./",
  plugins: [
    react(),
    tailwindcss(),
    {
      name: "manifest",
      generateBundle() {
        this.emitFile({
          type: "asset",
          fileName: "manifest.json",
          source: readFileSync(join(here, "manifest.json"), "utf8"),
        });
      },
    },
  ],
  build: {
    outDir: join(here, "..", "dist-extension"),
    emptyOutDir: true,
    // Its preload helper touches the page, which a service worker has not got.
    modulePreload: false,
    rollupOptions: {
      input: {
        popup: join(here, "popup.html"),
        background: join(here, "src/background.ts"),
      },
      output: { entryFileNames: "[name].js" },
    },
  },
});
