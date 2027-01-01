// Fetches the official aria2 build into src-tauri/binaries and checks it.
//
// aria2 publishes no checksum for this file. The one below was taken from the
// first download on 2027-01-01, and matches what Microsoft's winget package
// list records for the same URL (winget show aria2.aria2).
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const NAME = "aria2-1.37.0-win-64bit-build1";
const URL_OF_ZIP = `https://github.com/aria2/aria2/releases/download/release-1.37.0/${NAME}.zip`;
const ZIP_SHA256 =
  "67d015301eef0b612191212d564c5bb0a14b5b9c4796b76454276a4d28d9b288";
const EXE_SHA256 =
  "be2099c214f63a3cb4954b09a0becd6e2e34660b886d4c898d260febfe9d70c2";

const binaries = fileURLToPath(
  new URL("../src-tauri/binaries/", import.meta.url),
);
const program = join(binaries, "aria2c.exe");

const sha256 = (data) => createHash("sha256").update(data).digest("hex");

function check(what, data, expected) {
  const actual = sha256(data);
  if (actual !== expected) {
    throw new Error(`${what} has checksum ${actual}, expected ${expected}`);
  }
}

if (existsSync(program) && sha256(readFileSync(program)) === EXE_SHA256) {
  process.stdout.write("aria2c.exe is already here and matches.\n");
} else {
  const reply = await fetch(URL_OF_ZIP);
  if (!reply.ok) {
    throw new Error(`Download failed: ${reply.status} from ${URL_OF_ZIP}`);
  }
  const zip = Buffer.from(await reply.arrayBuffer());
  check("The aria2 zip", zip, ZIP_SHA256);

  const folder = mkdtempSync(join(tmpdir(), "grab-aria2-"));
  try {
    writeFileSync(join(folder, "aria2.zip"), zip);
    // Windows' own tar reads zip files. The one that comes with Git does not.
    execFileSync(join(process.env.SystemRoot, "System32", "tar.exe"), [
      "-xf",
      join(folder, "aria2.zip"),
      "-C",
      folder,
    ]);
    check(
      "aria2c.exe",
      readFileSync(join(folder, NAME, "aria2c.exe")),
      EXE_SHA256,
    );
    copyFileSync(join(folder, NAME, "aria2c.exe"), program);
    // aria2 is GPL: its licence travels with it.
    copyFileSync(join(folder, NAME, "COPYING"), join(binaries, "COPYING"));
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
  process.stdout.write(`Fetched ${program}\n`);
}
