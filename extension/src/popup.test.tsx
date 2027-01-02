// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { fakeChrome } from "./fake";
import { Popup } from "./Popup";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(options: Parameters<typeof fakeChrome>[0] = {}) {
  const fake = fakeChrome(options);
  vi.stubGlobal("chrome", fake.chrome);
  render(<Popup />);
  return { ...fake, user: userEvent.setup() };
}
const text = () => document.body.textContent ?? "";
const named = (name: string) =>
  screen.getByRole("switch", { name }) as HTMLInputElement;
const toggle = () => named("Let Grab catch downloads");
const youtube = () => named("Use my YouTube sign-in");

test("sends the page, once", async () => {
  const { user, chrome } = show();
  await screen.findByText("Connected");
  await user.click(screen.getByRole("button", { name: "Send to Grab" }));
  expect(chrome.runtime.sendNativeMessage).toHaveBeenLastCalledWith(
    "io.github.rkchellah.grab",
    { v: 1, type: "send", url: "https://example.com/page" },
  );
  const sent = screen.getByRole("button", { name: "Sent to Grab" });
  expect((sent as HTMLButtonElement).disabled).toBe(true);
});

test("a closed Grab still counts as connected", async () => {
  show({ reply: async () => ({ v: 1, type: "error", kind: "grabClosed" }) });
  expect(await screen.findByText("Connected")).toBeDefined();
});

test("says what to do when Chrome cannot reach Grab", async () => {
  show({ reply: () => Promise.reject(new Error("host not found")) });
  expect(await screen.findByText("Not connected")).toBeDefined();
  expect(text()).toContain("Open Grab and press Connect Chrome.");
  expect(screen.getByRole("button", { name: "Try again" })).toBeDefined();
});

test("a page that is not on the web cannot be sent", async () => {
  const fake = fakeChrome();
  fake.chrome.tabs.query.mockResolvedValue([
    { id: 7, url: "chrome://settings" },
  ]);
  vi.stubGlobal("chrome", fake.chrome);
  render(<Popup />);
  await screen.findByText(/This page cannot be sent/);
});

test("the switch asks Chrome for the permission, and gives it back", async () => {
  const { user, chrome, store } = show({ granted: true });
  await user.click(toggle());
  expect(chrome.permissions.request).toHaveBeenCalledWith({
    permissions: ["downloads"],
  });
  expect(store.catch).toBe(true);
  await user.click(toggle());
  expect(chrome.permissions.remove).toHaveBeenCalled();
  expect(store.catch).toBe(false);
});

test("stays off when Chrome says no", async () => {
  const { user, store } = show({ granted: false });
  await user.click(toggle());
  expect(toggle().checked).toBe(false);
  expect(text()).toContain("did not give permission");
  expect(store.catch).toBeUndefined();
});

test("shows what went wrong with the right-click menu, once", async () => {
  const { store, chrome } = show({ stored: { menuProblem: "refused" } });
  await screen.findByText("Grab did not take this link.");
  expect(store.menuProblem).toBeUndefined();
  expect(chrome.action.setBadgeText).toHaveBeenCalledWith({ text: "" });
});

test("the YouTube switch warns first, and asks Chrome only on Turn on", async () => {
  const { user, chrome, store } = show();
  await user.click(youtube());
  expect(text()).toContain("YouTube can block an account used this way");
  expect(document.activeElement?.textContent).toBe("Cancel");
  expect(chrome.permissions.request).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(youtube().checked).toBe(false);
  await user.click(youtube());
  await user.click(screen.getByRole("button", { name: "Turn on" }));
  expect(chrome.permissions.request).toHaveBeenCalledWith({
    permissions: ["cookies"],
    origins: ["https://*.youtube.com/*"],
  });
  expect(store.signin).toBe(true);
  await user.click(youtube());
  expect(store.signin).toBe(false);
  expect(chrome.permissions.remove).toHaveBeenCalledWith({
    permissions: ["cookies"],
    origins: ["https://*.youtube.com/*"],
  });
});

test("the YouTube switch stays off when Chrome says no", async () => {
  const { user, store } = show({ granted: false });
  await user.click(youtube());
  await user.click(screen.getByRole("button", { name: "Turn on" }));
  expect(youtube().checked).toBe(false);
  expect(text()).toContain("the YouTube sign-in stays off");
  expect(store.signin).toBeUndefined();
});

test.each([
  ["catching", toggle, "downloads stay in Chrome", false],
  ["the sign-in", youtube, "the YouTube sign-in stays off", true],
])(
  "%s says so when Chrome cannot ask, which is not a no",
  async (_, which, refusal, warns) => {
    const log = vi.spyOn(console, "error").mockImplementation(() => {});
    const { user, chrome, store } = show();
    chrome.permissions.request.mockRejectedValueOnce(new Error("made-up"));
    await user.click(which());
    if (warns)
      await user.click(screen.getByRole("button", { name: "Turn on" }));
    expect(which().checked).toBe(false);
    expect(text()).toContain("Chrome could not ask for permission.");
    expect(text()).not.toContain(refusal);
    expect(log).toHaveBeenCalledWith("made-up");
    expect(store).not.toHaveProperty(warns ? "signin" : "catch");
    log.mockRestore();
  },
);

test("catching stays off when Chrome says no", async () => {
  const { user, store } = show({ granted: false });
  await user.click(toggle());
  expect(toggle().checked).toBe(false);
  expect(text()).toContain("downloads stay in Chrome");
  expect(text()).not.toContain("could not ask");
  expect(store.catch).toBeUndefined();
});

test("opening the popup takes down the OK", async () => {
  const fake = fakeChrome();
  await fake.chrome.action.setBadgeText({ text: "OK" });
  vi.stubGlobal("chrome", fake.chrome);
  render(<Popup />);
  await vi.waitFor(async () =>
    expect(await fake.chrome.action.getBadgeText({})).toBe(""),
  );
});
