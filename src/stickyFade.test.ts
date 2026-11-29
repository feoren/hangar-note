import { describe, expect, it } from "vitest";

import { FADED_OPACITY, fadeVariables, isFaded, type FadeInputs } from "./stickyFade";

const idle: FadeInputs = {
  seeThrough: true,
  pointerInside: false,
  windowFocused: false,
  menuOpen: false,
};

describe("a see-through sticky note (ADR 0018)", () => {
  it("fades only while switched on, the pointer elsewhere, without focus and with its menu shut", () => {
    expect(isFaded(idle)).toBe(true);
    expect(isFaded({ ...idle, seeThrough: false })).toBe(false);
    expect(isFaded({ ...idle, pointerInside: true })).toBe(false);
    expect(isFaded({ ...idle, windowFocused: true })).toBe(false);
    expect(isFaded({ ...idle, menuOpen: true })).toBe(false);
  });

  it("never fades so far that the note is lost", () => {
    expect(FADED_OPACITY).toBeGreaterThanOrEqual(0.5);
    expect(FADED_OPACITY).toBeLessThan(1);
    expect(fadeVariables()).toEqual({ "--note-faded-opacity": "0.6" });
  });
});
