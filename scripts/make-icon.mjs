// Makes src-tauri/icons/icon.ico from the SVG files beside it, each size drawn
// from the drawing made for it. Run after changing one: node scripts/make-icon.mjs
// The Tauri CLI draws the PNGs. An .ico is a short directory followed by them:
// https://learn.microsoft.com/en-us/previous-versions/ms997538(v=msdn.10)

import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const icons = join(import.meta.dirname, "..", "src-tauri", "icons");
const tauri = join(
  import.meta.dirname,
  "..",
  "node_modules/@tauri-apps/cli/tauri.js",
);
const drawings = [
  ["grab-icon-small.svg", [16, 32]],
  ["grab-icon-24.svg", [24]],
  ["grab-icon.svg", [48, 64, 256]],
];

const work = mkdtempSync(join(tmpdir(), "grab-icon-"));
const pictures = drawings.flatMap(([drawing, sizes]) => {
  execFileSync(
    process.execPath,
    [tauri, "icon", join(icons, drawing), "-o", work, "--png", sizes.join()],
    { stdio: "inherit" },
  );
  return sizes.map((size) => ({
    size,
    png: readFileSync(join(work, `${size}x${size}.png`)),
  }));
});
rmSync(work, { recursive: true });
pictures.sort((a, b) => a.size - b.size);

const header = Buffer.alloc(6 + 16 * pictures.length);
header.writeUInt16LE(1, 2); // an icon
header.writeUInt16LE(pictures.length, 4);
let offset = header.length;
pictures.forEach(({ size, png }, index) => {
  const entry = 6 + 16 * index;
  header.writeUInt8(size % 256, entry); // 0 stands for 256
  header.writeUInt8(size % 256, entry + 1);
  header.writeUInt16LE(1, entry + 4); // planes
  header.writeUInt16LE(32, entry + 6); // bits per pixel
  header.writeUInt32LE(png.length, entry + 8);
  header.writeUInt32LE(offset, entry + 12);
  offset += png.length;
});
writeFileSync(
  join(icons, "icon.ico"),
  Buffer.concat([header, ...pictures.map((picture) => picture.png)]),
);
