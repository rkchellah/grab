// @vitest-environment jsdom

import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { show, text } from "./testing";

const LINK = "https://videos.example.com/watch/flat-bread";

test("a link from Chrome opens the add dialog and looks it up", async () => {
  const { send, backend } = show("together");
  const look = vi.spyOn(backend, "checkLink");
  await screen.findAllByRole("listitem");
  await send({ type: "fromChrome", link: LINK, signedIn: false });
  expect(screen.getByRole("dialog")).toBeDefined();
  expect(text()).toContain("Sent from Chrome.");
  expect(look).toHaveBeenCalledExactlyOnceWith(LINK, true);
});

test("a second link takes the first one's place", async () => {
  const { send, backend } = show("together");
  const look = vi.spyOn(backend, "checkLink");
  await screen.findAllByRole("listitem");
  await send({ type: "fromChrome", link: LINK, signedIn: false });
  await send({ type: "fromChrome", link: `${LINK}-2`, signedIn: false });
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(look).toHaveBeenLastCalledWith(`${LINK}-2`, true);
});

test("says when the YouTube sign-in came along", async () => {
  const { send } = show("together");
  await screen.findAllByRole("listitem");
  await send({ type: "fromChrome", link: LINK, signedIn: true });
  expect(text()).toContain("Sent from Chrome, with your YouTube sign-in.");
});

test("a link typed over the sent one never uses its sign-in", async () => {
  const { send, backend, user } = show("together");
  const look = vi.spyOn(backend, "checkLink").mockRejectedValueOnce({
    kind: "network",
  });
  await screen.findAllByRole("listitem");
  await send({ type: "fromChrome", link: LINK, signedIn: true });
  const box = screen.getByRole("dialog").querySelector("input");
  if (!box) throw new Error("no box");
  await user.clear(box);
  await user.type(box, `${LINK}{Enter}`);
  expect(look).toHaveBeenLastCalledWith(LINK);
  expect(text()).not.toContain("with your YouTube sign-in");
});

test.each([
  [true, "even with your sign-in"],
  [false, "Try again in a moment. If it keeps happening"],
])("a refused sent video, signed in %s", async (signedIn, words) => {
  const { send, backend } = show("together");
  vi.spyOn(backend, "checkLink").mockRejectedValueOnce({ kind: "robotCheck" });
  await screen.findAllByRole("listitem");
  await send({
    type: "fromChrome",
    link: "https://www.youtube.com/watch?v=made-up",
    signedIn,
  });
  expect(text()).toContain(words);
});
