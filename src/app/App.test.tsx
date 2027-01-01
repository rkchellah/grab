// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { App } from ".";

afterEach(cleanup);

test("the window shows the downloads", () => {
  render(<App />);
  expect(
    screen.getByRole("textbox", { name: "Link to download" }),
  ).toBeDefined();
});
