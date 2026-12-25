// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import {
  AREA_LINE_NUMBERS,
  forgetUnsavedLineNumbers,
  LINE_NUMBERS_DEFAULT,
  parseLineNumbers,
  readLineNumbers,
  STICKY_LINE_NUMBERS,
  writeLineNumbers,
} from "./lineNumbersChoice";

afterEach(() => {
  vi.restoreAllMocks();
  forgetUnsavedLineNumbers();
  localStorage.clear();
});

describe.each([
  ["sticky notes", STICKY_LINE_NUMBERS, "hangar-note.sticky.lineNumbers", AREA_LINE_NUMBERS],
  ["the notes area", AREA_LINE_NUMBERS, "hangar-note.area.lineNumbers", STICKY_LINE_NUMBERS],
] as const)("the line numbers of %s", (_, choice, key, other) => {
  it("are off unless stored otherwise", () => {
    expect(LINE_NUMBERS_DEFAULT).toBe(false);
    expect(readLineNumbers(choice)).toBe(false);
    expect(parseLineNumbers("1")).toBe(true);
    expect(parseLineNumbers("0")).toBe(false);
    for (const value of [null, "", "true", "yes"]) {
      expect(parseLineNumbers(value)).toBe(LINE_NUMBERS_DEFAULT);
    }
  });

  it("are kept in storage under their own key, apart from the other choice", () => {
    writeLineNumbers(choice, true);
    expect(localStorage.getItem(key)).toBe("1");
    expect(readLineNumbers(choice)).toBe(true);
    expect(readLineNumbers(other)).toBe(false);
    writeLineNumbers(choice, false);
    expect(readLineNumbers(choice)).toBe(false);
  });

  it("fall back to the default when storage refuses to be read", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(readLineNumbers(choice)).toBe(LINE_NUMBERS_DEFAULT);
  });

  it("hold for this window when storage refuses to keep them", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("full");
    });
    writeLineNumbers(choice, true);
    expect(readLineNumbers(choice)).toBe(true);
    expect(readLineNumbers(other)).toBe(false);
  });
});
