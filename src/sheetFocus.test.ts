// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it } from "vitest";

import { keepTabIn } from "./sheetFocus";

let sheet: HTMLElement;
const stop = (id: string) => {
  const found = sheet.querySelector<HTMLElement>(`#${id}`);
  if (found === null) throw new Error(`no ${id}`);
  return found;
};
/** Tab at `id`; `taken`: something inside the sheet used the key itself. */
const tab = (id: string, { shiftKey = false, taken = false } = {}) => {
  stop(id).focus();
  let prevented = taken;
  keepTabIn({
    key: "Tab",
    shiftKey,
    defaultPrevented: taken,
    currentTarget: sheet,
    preventDefault: () => {
      prevented = true;
    },
  });
  return { at: document.activeElement?.id, prevented };
};

// The text has no tabindex, as the editor's: Chromium and happy-dom then say -1, but Tab reaches it.
beforeEach(() => {
  sheet = document.createElement("section");
  sheet.innerHTML =
    '<button id="first"></button><button id="between"></button>' +
    '<div id="text" contenteditable="true"></div>' +
    '<button id="format" tabindex="-1"></button><p hidden><button id="hidden"></button></p>';
  document.body.append(sheet);
});
afterEach(() => {
  sheet.remove();
});

it("goes from either end to the other, past what Tab never reaches", () => {
  expect(tab("text")).toEqual({ at: "first", prevented: true });
  expect(tab("first", { shiftKey: true })).toEqual({ at: "text", prevented: true });
  // Not the end, although the text after it says -1: Tab goes on into the text.
  expect(tab("between")).toEqual({ at: "between", prevented: false });
});

it("leaves a Tab alone that indented a list in the text", () => {
  expect(tab("text", { taken: true })).toEqual({ at: "text", prevented: true });
});
