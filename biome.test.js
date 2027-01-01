// Proves that biome.json rejects bad imports between verticals, by linting
// small files in a temporary folder with the real config.
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";

const biome = createRequire(import.meta.url).resolve(
  "@biomejs/biome/bin/biome",
);

// [folder of the importing file, what it imports, expected result]
const cases = [
  ["src", "./app", "allowed"],
  ["src", "./app/App", "rejected"],
  ["src/app", "./App", "allowed"],
  ["src/app", "../downloads", "allowed"],
  ["src/app", "../downloads/queue", "rejected"],
  ["src/app", "../downloads/list/row", "rejected"],
  ["src/app/nested", "../../downloads", "allowed"],
  ["src/app/nested", "../../downloads/queue", "rejected"],
  ["src/downloads", "./queue", "allowed"],
  ["src/downloads", "../shared", "allowed"],
  ["src/downloads", "../shared/button", "rejected"],
  ["src/downloads", "../app", "rejected"],
  ["src/downloads", "../media", "rejected"],
  ["src/downloads/nested", "../../media", "rejected"],
  ["src/media", "../downloads", "allowed"],
  ["src/media", "../browser", "rejected"],
  ["src/browser", "../downloads", "allowed"],
  ["src/browser", "../settings", "rejected"],
  ["src/settings", "../shared", "allowed"],
  ["src/settings", "../downloads", "rejected"],
  ["src/shared", "react", "allowed"],
  ["src/shared", "../downloads", "rejected"],
  ["src", "@tauri-apps/api/app", "allowed"],
  ["src/app", "./downloads/badge", "allowed"],
  ["src/app", "@tauri-apps/api/app", "allowed"],
  ["src/downloads", "@tauri-apps/api/app", "allowed"],
  ["src/downloads", "./media", "allowed"],
  ["src/downloads", "./shared/row", "allowed"],
  ["src/downloads", "./../media", "rejected"],
  ["src/downloads", "./nested/../../media", "rejected"],
  ["src/downloads", "./../shared/button", "rejected"],
  ["src/app", "./../downloads/queue", "rejected"],
  ["src/shared", "@tauri-apps/api/app", "allowed"],
  ["src/shared", "./settings", "allowed"],
];

let folder;
let diagnostics;

beforeAll(() => {
  folder = mkdtempSync(join(tmpdir(), "grab-boundaries-"));
  copyFileSync("biome.json", join(folder, "biome.json"));
  // Biome stops if it finds no rules in the ignore file its config turns on.
  copyFileSync(".gitignore", join(folder, ".gitignore"));
  cases.forEach(([from, source], index) => {
    mkdirSync(join(folder, from), { recursive: true });
    writeFileSync(
      join(folder, from, `case${index}.ts`),
      `import { x } from "${source}";\n\nx();\n`,
    );
  });
  const run = spawnSync(
    process.execPath,
    [biome, "lint", "--reporter=json", "--max-diagnostics=none", "."],
    { cwd: folder, encoding: "utf8" },
  );
  diagnostics = JSON.parse(run.stdout).diagnostics;
});

afterAll(() => rmSync(folder, { recursive: true, force: true }));

test.each(cases)("%s importing %s is %s", (from, source, expected) => {
  const index = cases.findIndex((c) => c[0] === from && c[1] === source);
  const found = diagnostics
    .filter((d) => JSON.stringify(d.location).includes(`case${index}.ts`))
    .map((d) => d.category);
  expect(found).toEqual(
    expected === "rejected" ? ["lint/style/noRestrictedImports"] : [],
  );
});
