import { expect, test } from "vitest";
import type { Download, GrabError } from "./contract";
import { formatSize, formatSpeed, formatTimeLeft } from "./format";
import { commandErrorText, failureText, linkErrorText } from "./wording";

const errors: Record<GrabError["kind"], GrabError> = {
  invalidLink: { kind: "invalidLink" },
  notFound: { kind: "notFound" },
  accessDenied: { kind: "accessDenied" },
  network: { kind: "network" },
  server: { kind: "server" },
  diskFull: { kind: "diskFull", drive: "C:", neededBytes: null },
  cannotWrite: { kind: "cannotWrite" },
  fileChanged: { kind: "fileChanged" },
  fileMissing: { kind: "fileMissing" },
  engine: { kind: "engine" },
  videoGone: { kind: "videoGone" },
  signInNeeded: { kind: "signInNeeded" },
  robotCheck: { kind: "robotCheck" },
  liveVideo: { kind: "liveVideo" },
  noVideo: { kind: "noVideo" },
  videoHelper: { kind: "videoHelper" },
  nameTaken: { kind: "nameTaken" },
  nameNotAllowed: { kind: "nameNotAllowed" },
  outOfDate: { kind: "outOfDate" },
  unknown: { kind: "unknown" },
};

const download = (canResume: boolean): Download => ({
  id: "1",
  name: "a.zip",
  host: "example.org",
  totalBytes: 10,
  receivedBytes: 5,
  canResume,
  pieces: null,
  video: null,
  canOpen: false,
  state: { status: "queued" },
});

test.each(Object.values(errors))("$kind has wording everywhere", (error) => {
  for (const sentence of [
    linkErrorText(error),
    failureText(download(true), error),
    failureText(download(false), error),
    commandErrorText("pause a.zip", error, "a.zip"),
  ]) {
    expect(sentence).toMatch(/\.$/);
    expect(sentence).not.toMatch(/undefined|null|NaN/);
  }
});

test.each(Object.values(errors))(
  "$kind: a download that cannot resume is never told its part is kept",
  (error) => {
    const sentence = failureText(download(false), error);
    expect(sentence).not.toContain("kept");
    // About the video itself, so there is nothing to say about resuming.
    const final = ["videoGone", "signInNeeded", "liveVideo", "noVideo"];
    expect(sentence.includes("starts again from zero")).toBe(
      !final.includes(error.kind),
    );
  },
);

test("a changed file is not said to be kept", () => {
  expect(failureText(download(true), errors.fileChanged)).not.toContain("kept");
});

test("sizes, speeds and times", () => {
  expect(formatSize(0)).toBe("0 MB");
  expect(formatSize(2048)).toBe("2 KB");
  expect(formatSize(1.5 * 1024 ** 3)).toBe("1.5 GB");
  expect(formatSpeed(512 * 1024)).toBe("512 KB/s");
  expect(formatTimeLeft(3599)).toBe("1 h 0 min left");
  expect(formatTimeLeft(5400)).toBe("1 h 30 min left");
});

test("a refused YouTube download says to send it from Chrome", () => {
  for (const error of [errors.signInNeeded, errors.robotCheck]) {
    const youtube = { ...download(false), host: "www.youtube.com" };
    expect(failureText(youtube, error)).toContain(
      "Chrome with Use my YouTube sign-in",
    );
    expect(linkErrorText(error, "https://youtu.be/1")).toContain(
      "Chrome with Use my YouTube sign-in",
    );
    const other = { ...download(false), host: "youtube.com.evil.test" };
    expect(failureText(other, error)).not.toContain("from Chrome");
    expect(
      linkErrorText(error, "https://evil.test/?u=youtube.com"),
    ).not.toContain("from Chrome");
  }
});

test("with the sign-in already used, a refusal does not ask for it again", () => {
  for (const error of [errors.signInNeeded, errors.robotCheck]) {
    const words = linkErrorText(error, "https://youtu.be/1", true);
    expect(words).toContain("even with your sign-in. Wait a while");
    expect(words).not.toContain("from Chrome");
  }
});

test("a passing robot check says to wait before using the sign-in", () => {
  const row = { ...download(true), host: "www.youtube.com", receivedBytes: 5 };
  expect(failureText(row, errors.robotCheck)).toContain(
    "Retry in a moment. If it keeps happening, send the video from Chrome with Use my YouTube sign-in turned on. The part you have is kept.",
  );
  expect(linkErrorText(errors.robotCheck, "https://youtu.be/1")).toContain(
    "Try again in a moment. If it keeps happening, send the video",
  );
});
