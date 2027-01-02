// @vitest-environment jsdom
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { fakeChrome } from "./fake";
import { MOST, pickFiles, readLinks } from "./files";
import { Popup } from "./Popup";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

const link = (href: string, download = false) => ({ href, download });
const names = (...hrefs: string[]) =>
  pickFiles(hrefs.map((href) => link(href))).files.map((file) => file.name);

test("reads the links of a page, not their words", () => {
  document.body.innerHTML = `
    <a href="/a.zip">report.pdf</a>
    <a href="/get?id=1" download="x.pdf">x</a>
    <a name="no-address">y</a>
    <svg><a href="/drawing.zip"></a></svg>`;
  expect(readLinks()).toEqual([
    { href: `${location.origin}/a.zip`, download: false },
    { href: `${location.origin}/get?id=1`, download: true },
  ]);
});

test("takes files, and leaves pages and other kinds of link", () => {
  expect(
    names(
      "https://a.test/one.zip?x=1#top",
      "https://a.test/TWO.TAR.GZ",
      "https://a.test/page.html",
      "https://a.test/index.php",
      "https://a.test/photo.jpg",
      "https://a.test/folder/",
      "https://a.test/.zip",
      "ftp://a.test/three.zip",
      "data:text/plain,four.txt",
      "javascript:five.zip",
      "not a link.zip",
    ),
  ).toEqual(["one.zip", "TWO.TAR.GZ"]);
});

test("a download attribute makes a file, named by the address", () => {
  const { files } = pickFiles([
    link("https://a.test/get?id=1", true),
    link("https://a.test/", true),
  ]);
  expect(files).toEqual([
    { url: "https://a.test/get?id=1", name: "get", fileName: undefined },
    { url: "https://a.test/", name: "a.test", fileName: undefined },
  ]);
});

test("GitHub: a file's page is left, its archives are taken", () => {
  const repo = "https://github.com/o/r";
  const { files } = pickFiles(
    [
      `${repo}/blob/main/x.zip`,
      `${repo}/blob/main/y.zip?raw=true`,
      `${repo}/releases/download/v1/app.zip`,
      `${repo}/archive/refs/tags/v1.zip`,
      "https://gitlab.com/o/r/-/blob/main/z.zip",
    ].map((href) => link(href)),
  );
  expect(files.map((file) => [file.name, file.fileName])).toEqual([
    ["y.zip", "y.zip"],
    ["app.zip", "app.zip"],
    // Grab takes GitHub's own name for this one.
    ["v1.zip", undefined],
  ]);
});

test("a hostile name cannot turn, hide or leave its row", () => {
  expect(
    names(
      // Right-to-left override, which would show "annexe.pdf" for an .exe.
      "https://a.test/ann%E2%80%AEfdp.exe",
      "https://a.test/a%E2%80%8Bb%00%0A.zip",
      "https://a.test/a.pdf%20%20%20%C2%A0%20.exe",
      "https://a.test/..%2F..%5Cevil.exe",
      "https://a.test/%ff.zip",
      "https://a.test/%3Cimg%20src=x%3E.zip",
    ),
  ).toEqual([
    "annfdp.exe",
    "ab.zip",
    "a.pdf .exe",
    "evil.exe",
    "%ff.zip",
    "<img src=x>.zip",
  ]);
});

test("a long name is cut and keeps its ending", () => {
  const [name] = names(`https://a.test/${"a".repeat(400)}.exe`);
  expect(name).toHaveLength(120);
  expect(name?.endsWith("aaa.exe")).toBe(true);
});

test("each address once, in the page's order, no more than the most", () => {
  expect(names("https://a.test/b.zip", "https://a.test/a.zip")).toEqual([
    "b.zip",
    "a.zip",
  ]);
  expect(names("https://a.test/a.zip", "https://a.test/a.zip#x")).toHaveLength(
    1,
  );
  const many = Array.from({ length: MOST + 1 }, (_, i) =>
    link(`https://a.test/${i}.zip`),
  );
  const found = pickFiles(many);
  expect([found.files.length, found.more]).toEqual([MOST, true]);
  expect(pickFiles(many.slice(1)).more).toBe(false);
});

test("anything else from the page is nothing", () => {
  for (const odd of [undefined, null, 4, "a.zip", {}])
    expect(pickFiles(odd).files).toEqual([]);
  expect(
    pickFiles([
      null,
      "https://a.test/a.zip",
      { href: 4, download: true },
      { download: true },
      link(`https://a.test/${"a".repeat(9000)}.zip`),
      { href: "https://a.test/get", download: "yes" },
    ]).files,
  ).toEqual([]);
});

function show(options: Parameters<typeof fakeChrome>[0] = {}) {
  const fake = fakeChrome({
    links: [link("https://a.test/one.zip"), link("https://a.test/two.exe")],
    ...options,
  });
  vi.stubGlobal("chrome", fake.chrome);
  render(<Popup />);
  return { ...fake, user: userEvent.setup() };
}
/** The popup's ping is answered "ok"; the file gets the answer the test says. */
const answers = (reply: unknown) => {
  let pinged = false;
  return async () => {
    if (pinged) return reply;
    pinged = true;
    return { v: 1, type: "ok" };
  };
};
const press = async (
  user: ReturnType<typeof userEvent.setup>,
  name: string,
) => {
  await user.click(await screen.findByRole("button", { name }));
};

test("lists the files, and the other button is for a video", async () => {
  const { chrome } = show();
  const list = await screen.findByRole("region", {
    name: /Files on this page/,
  });
  expect(within(list).getAllByRole("button")).toHaveLength(2);
  screen.getByRole("button", { name: "Find a video on this page" });
  expect(chrome.scripting.executeScript).toHaveBeenCalledWith({
    target: { tabId: 7 },
    func: readLinks,
  });
});

test("a press sends the file, without cookies, and once", async () => {
  const { user, chrome } = show();
  await press(user, "Download one.zip");
  await press(user, "Sent one.zip");
  const sent = chrome.runtime.sendNativeMessage.mock.calls.map(
    ([, message]) => message,
  );
  expect(sent).toEqual([
    { v: 1, type: "ping" },
    {
      v: 1,
      type: "catch",
      url: "https://a.test/one.zip",
      fileName: "one.zip",
    },
  ]);
  expect(
    screen.getByRole("button", { name: "Download two.exe" }),
  ).toBeDefined();
});

test.each([
  ["refused", "Grab could not take this."],
  ["grabClosed", "No answer from Grab."],
  ["invalidLink", "Grab cannot download this link."],
  ["newerVersion", "Grab is older than this extension."],
])("%s is said by the row, which can be tried again", async (kind, words) => {
  const { user, chrome } = show({
    reply: answers({ v: 1, type: "error", kind }),
  });
  await press(user, "Download one.zip");
  expect((await screen.findByRole("alert")).textContent).toContain(words);
  expect(screen.queryByRole("button", { name: "Sent one.zip" })).toBeNull();
  await press(user, "Try again one.zip");
  expect(chrome.runtime.sendNativeMessage).toHaveBeenCalledTimes(3);
});

test("a script Chrome refuses leaves the popup as it was", async () => {
  const fake = fakeChrome();
  fake.chrome.scripting.executeScript.mockRejectedValue(new Error("no access"));
  vi.stubGlobal("chrome", fake.chrome);
  render(<Popup />);
  await screen.findByText("Connected");
  screen.getByRole("button", { name: "Send to Grab" });
  expect(screen.queryByText("Files on this page")).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a page that is not on the web is not read", async () => {
  const fake = fakeChrome();
  fake.chrome.tabs.query.mockResolvedValue([
    { id: 7, url: "chrome://settings" },
  ]);
  vi.stubGlobal("chrome", fake.chrome);
  render(<Popup />);
  await screen.findByText(/This page cannot be sent/);
  expect(fake.chrome.scripting.executeScript).not.toHaveBeenCalled();
});
