// Fetches the programs Grab runs into src-tauri/binaries, with their licences,
// and checks every file against a pinned SHA-256.
//
// Where the checksums come from, all on 2027-01-01:
// - aria2 publishes none. The one for its zip was taken from the first download
//   and matches what Microsoft's winget package list records for the same URL
//   (winget show aria2.aria2).
// - yt-dlp: SHA2-256SUMS in its release.
// - Deno: the .sha256sum file beside the zip in its release.
// - FFmpeg: the digest GitHub gives for the release file. FFmpeg publishes no
//   programs itself; https://ffmpeg.org/download.html leads to gyan.dev, whose
//   releases are at github.com/GyanD/codexffmpeg. This build is GPLv3.
// - The programs inside the zips, and the licences: taken from those downloads.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const GITHUB = "https://github.com";
const RAW = "https://raw.githubusercontent.com";
const YT_DLP = "2026.12.12";
const DENO = "v2.9.9";
const FFMPEG = "ffmpeg-9.1-essentials_build";
const ARIA2 = "aria2-1.37.0-win-64bit-build1";

// Each entry is [file name in binaries, where it comes from, its SHA-256].
const FILES = [
  [
    "yt-dlp.exe",
    `${GITHUB}/yt-dlp/yt-dlp/releases/download/${YT_DLP}/yt-dlp.exe`,
    "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6",
  ],
  [
    "yt-dlp-LICENSE.txt",
    `${RAW}/yt-dlp/yt-dlp/${YT_DLP}/LICENSE`,
    "7e12e5df4bae12cb21581ba157ced20e1986a0508dd10d0e8a4ab9a4cf94e85c",
  ],
  [
    "yt-dlp-THIRD_PARTY_LICENSES.txt",
    `${RAW}/yt-dlp/yt-dlp/${YT_DLP}/THIRD_PARTY_LICENSES.txt`,
    "510233b06ab5222b087d3384ac82ee3f369fde9991fb71e08175d88b72383584",
  ],
  [
    "deno-LICENSE.md",
    `${RAW}/denoland/deno/${DENO}/LICENSE.md`,
    "f62497fffecc0852960c8d3e6934b9db86d16396e9b604072e923892cae3a588",
  ],
];

const ZIPS = [
  {
    url: `${GITHUB}/aria2/aria2/releases/download/release-1.37.0/${ARIA2}.zip`,
    sha256: "67d015301eef0b612191212d564c5bb0a14b5b9c4796b76454276a4d28d9b288",
    files: [
      [
        "aria2c.exe",
        `${ARIA2}/aria2c.exe`,
        "be2099c214f63a3cb4954b09a0becd6e2e34660b886d4c898d260febfe9d70c2",
      ],
      // aria2 is GPL: its licence travels with it.
      [
        "COPYING",
        `${ARIA2}/COPYING`,
        "8177f97513213526df2cf6184d8ff986c675afb514d4e68a404010521b880643",
      ],
    ],
  },
  {
    url: `${GITHUB}/denoland/deno/releases/download/${DENO}/deno-x86_64-pc-windows-msvc.zip`,
    sha256: "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade",
    files: [
      [
        "deno.exe",
        "deno.exe",
        "0c4af03c7512cd49fb3133539a75d4df13359ea4dc60fbf0029c8303ec061b88",
      ],
    ],
  },
  {
    url: `${GITHUB}/GyanD/codexffmpeg/releases/download/9.1/${FFMPEG}.zip`,
    sha256: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
    files: [
      [
        "ffmpeg.exe",
        `${FFMPEG}/bin/ffmpeg.exe`,
        "ed8f66cb877087a96f5bbb40a2944f0e764f2ad8870d5cb647360d912e62bc07",
      ],
      [
        "ffmpeg-LICENSE.txt",
        `${FFMPEG}/LICENSE`,
        "8ceb4b9ee5adedde47b31e975c1d90c73ad27b6b165a1dcd80c7c545eb65b903",
      ],
    ],
  },
];

const binaries = fileURLToPath(
  new URL("../src-tauri/binaries/", import.meta.url),
);

const sha256 = (data) => createHash("sha256").update(data).digest("hex");

const isHere = (name, expected) =>
  existsSync(join(binaries, name)) &&
  sha256(readFileSync(join(binaries, name))) === expected;

function check(what, data, expected) {
  const actual = sha256(data);
  if (actual !== expected) {
    throw new Error(`${what} has checksum ${actual}, expected ${expected}`);
  }
}

async function download(url) {
  const reply = await fetch(url);
  if (!reply.ok) {
    throw new Error(`Download failed: ${reply.status} from ${url}`);
  }
  return Buffer.from(await reply.arrayBuffer());
}

mkdirSync(binaries, { recursive: true });

for (const [name, url, expected] of FILES) {
  if (isHere(name, expected)) continue;
  const data = await download(url);
  check(name, data, expected);
  writeFileSync(join(binaries, name), data);
  process.stdout.write(`Fetched ${name}\n`);
}

for (const zip of ZIPS) {
  if (zip.files.every(([name, , expected]) => isHere(name, expected))) continue;
  const data = await download(zip.url);
  check(zip.url, data, zip.sha256);

  const folder = mkdtempSync(join(tmpdir(), "grab-fetch-"));
  try {
    writeFileSync(join(folder, "program.zip"), data);
    // Windows' own tar reads zip files. The one that comes with Git does not.
    execFileSync(join(process.env.SystemRoot, "System32", "tar.exe"), [
      "-xf",
      join(folder, "program.zip"),
      "-C",
      folder,
    ]);
    for (const [name, inside, expected] of zip.files) {
      const file = join(folder, inside);
      check(name, readFileSync(file), expected);
      copyFileSync(file, join(binaries, name));
      process.stdout.write(`Fetched ${name}\n`);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}
process.stdout.write("Every program is here and matches.\n");
