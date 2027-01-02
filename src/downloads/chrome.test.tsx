// @vitest-environment jsdom

import { screen } from "@testing-library/react";
import { expect, test, vi } from "vitest";
import { show, text } from "./testing";

const LINK = "https://videos.example.com/watch/flat-bread";

test("a link from Chrome opens the add dialog and looks it up", async () => {
  const { send, backend } = show("together");
  const look = vi.spyOn(backend, "checkLink");
  await screen.findAllByRole("listitem");
  await send({ type: "fromChrome", link: LINK });
  expect(screen.getByRole("dialog")).toBeDefined();
  expect(text()).toContain("Sent from Chrome.");
  expect(look).toHaveBeenCalledExactlyOnceWith(LINK);
});

test("a second link takes the first one's place", async () => {
  const { send, backend } = show("together");
  const look = vi.spyOn(backend, "checkLink");
  await screen.findAllByRole("listitem");
  await send({ type: "fromChrome", link: LINK });
  await send({ type: "fromChrome", link: `${LINK}-2` });
  expect(screen.getAllByRole("dialog")).toHaveLength(1);
  expect(look).toHaveBeenLastCalledWith(`${LINK}-2`);
});
