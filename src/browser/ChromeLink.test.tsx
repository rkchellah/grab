// @vitest-environment jsdom
import { act, cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, test, vi } from "vitest";
import { type ChromeBackend, createFakeChrome } from "./backend";
import { ASK_EVERY_MS, ChromeLink } from "./ChromeLink";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const button = (name: string) => screen.findByRole("button", { name });
const text = () => document.body.textContent ?? "";

async function show(backend: ChromeBackend) {
  render(<ChromeLink backend={backend} />);
  await act(async () => {});
  return userEvent.setup();
}

test("connecting asks first, then shows the steps and the folder", async () => {
  const backend = createFakeChrome();
  const connect = vi.spyOn(backend, "connectChrome");
  const user = await show(backend);
  await user.click(await button("Connect Chrome"));
  expect(connect).not.toHaveBeenCalled();
  await user.click(
    screen.getAllByRole("button", { name: "Connect Chrome" })[1] as Element,
  );
  expect(connect).toHaveBeenCalledOnce();
  expect(text()).toContain("Now add Grab to Chrome");
  expect(text()).toContain("C:\\Program Files\\Grab\\extension");
  expect(text()).toContain("Click the Grab icon in Chrome.");
  await user.click(await button("Done"));
  expect(await button("Waiting for Chrome")).toBeDefined();
});

test("waiting turns into connected without a click", async () => {
  vi.useFakeTimers();
  let connected = false;
  render(
    <ChromeLink
      backend={{
        ...createFakeChrome("waiting"),
        chromeStatus: async () => (connected ? "connected" : "waiting"),
      }}
    />,
  );
  await act(async () => {});
  connected = true;
  await act(() => vi.advanceTimersByTimeAsync(ASK_EVERY_MS));
  expect(
    screen.getByRole("button", { name: "Chrome connected" }),
  ).toBeDefined();
});

test("disconnect goes back to the start", async () => {
  const user = await show(createFakeChrome("connected"));
  await user.click(await button("Chrome connected"));
  await user.click(await button("Disconnect"));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(await button("Connect Chrome")).toBeDefined();
});

test("a failure is said in the dialog, which stays", async () => {
  const user = await show({
    ...createFakeChrome("connected"),
    disconnectChrome: () => Promise.reject({ kind: "unknown" }),
    showExtensionFolder: () => Promise.reject({ kind: "fileMissing" }),
  });
  await user.click(await button("Chrome connected"));
  await user.click(await button("Disconnect"));
  expect(screen.getByRole("alert").textContent).toContain(
    "could not disconnect",
  );
  await user.click(await button("Show folder"));
  expect(screen.getByRole("alert").textContent).toContain("folder is missing");
});
