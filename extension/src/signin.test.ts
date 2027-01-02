// Made-up cookies only.
import { afterEach, expect, test, vi } from "vitest";
import { fakeChrome } from "./fake";
import { isYouTube, sendLink } from "./signin";

afterEach(() => vi.unstubAllGlobals());

const cookie = (change: Partial<ChromeCookie> = {}): ChromeCookie => ({
  name: "SID",
  value: "made-up",
  domain: ".youtube.com",
  path: "/",
  secure: true,
  expirationDate: 2_000_000_000.5,
  ...change,
});
const VIDEO = "https://www.youtube.com/watch?v=made-up";

function setup(options: Parameters<typeof fakeChrome>[0] = {}) {
  const fake = fakeChrome({
    cookies: [cookie()],
    ...options,
    stored: { signin: true, ...options.stored },
  });
  vi.stubGlobal("chrome", fake.chrome);
  return fake;
}
const message = (fake: ReturnType<typeof fakeChrome>) =>
  fake.chrome.runtime.sendNativeMessage.mock.calls[0]?.[1];

test("a YouTube link takes the cookies along", async () => {
  const fake = setup({
    cookies: [
      cookie(),
      cookie({ name: "PREF", expirationDate: undefined }),
      cookie({ domain: "youtube.com.evil.test" }),
      cookie({ name: "BROKEN", value: "a\tb" }),
    ],
  });
  await sendLink(VIDEO);
  expect(message(fake)).toEqual({
    v: 1,
    type: "send",
    url: VIDEO,
    cookies: [
      {
        name: "SID",
        value: "made-up",
        domain: ".youtube.com",
        path: "/",
        secure: true,
        expires: 2_000_000_000,
      },
      {
        name: "PREF",
        value: "made-up",
        domain: ".youtube.com",
        path: "/",
        secure: true,
      },
    ],
  });
  expect(fake.chrome.cookies.getAll).toHaveBeenCalledWith({
    domain: "youtube.com",
  });
});

test.each([
  "https://youtube.com/watch?v=1",
  "https://m.youtube.com/watch?v=1",
  "https://youtu.be/1",
])("%s is YouTube", (link) => expect(isYouTube(link)).toBe(true));

test.each([
  "https://youtube.com.evil.test/watch?v=1",
  "https://evil.test/?u=youtube.com",
  "https://evil.test/youtube.com/watch",
  "https://notyoutube.com/watch?v=1",
  "https://youtube.com@evil.test/",
  "ftp://youtube.com/1",
  "not a link",
])("no cookie goes with %s", async (link) => {
  const fake = setup();
  await sendLink(link);
  expect(fake.chrome.cookies.getAll).not.toHaveBeenCalled();
  expect(message(fake)).toStrictEqual({ v: 1, type: "send", url: link });
});

test.each([
  ["with the switch off", { stored: { signin: false } }],
  ["with the permission taken away", { granted: false }],
])("no cookie is read %s", async (_, options) => {
  const fake = setup(options);
  await sendLink(VIDEO);
  expect(fake.chrome.cookies.getAll).not.toHaveBeenCalled();
  expect(message(fake)).toStrictEqual({ v: 1, type: "send", url: VIDEO });
});

test("the link still goes when the cookies cannot be read", async () => {
  const fake = setup();
  fake.chrome.cookies.getAll.mockRejectedValueOnce(new Error("no"));
  await sendLink(VIDEO);
  expect(message(fake)).toStrictEqual({ v: 1, type: "send", url: VIDEO });
});

test("a caught download never takes cookies", async () => {
  const { take } = await import("./catch");
  const { item } = await import("./fake");
  const one = item({ finalUrl: VIDEO });
  const fake = setup({ items: [one], stored: { catch: true } });
  await take(one);
  expect(fake.chrome.cookies.getAll).not.toHaveBeenCalled();
  expect(message(fake)).not.toHaveProperty("cookies");
});
