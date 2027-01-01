import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { App } from ".";

test("the window shows the app name", () => {
  expect(renderToStaticMarkup(<App />)).toMatch(/<h1[^>]*>Grab<\/h1>/);
});
