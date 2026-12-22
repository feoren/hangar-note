import { describe, expect, it } from "vitest";

import { NOTE_COLORS, type NoteColor } from "./colors";
import { colorDots } from "./sidebarColors";

describe("colorDots", () => {
  it("has all eight in the colors' own order, the unused with 0", () => {
    const dots = colorDots(
      new Map<NoteColor, number>([
        ["sky", 3],
        ["lemon", 1],
      ]),
      new Set(),
    );
    expect(dots.map((dot) => dot.color)).toEqual([...NOTE_COLORS]);
    expect(dots.filter((dot) => dot.count > 0)).toEqual([
      { color: "lemon", count: 1 },
      { color: "sky", count: 3 },
    ]);
  });

  it("has none while there is nothing to filter", () => {
    expect(colorDots(new Map(), new Set())).toEqual([]);
    expect(colorDots(new Map<NoteColor, number>([["sky", 0]]), new Set())).toEqual([]);
  });

  it("stays for a chosen color that no shown note uses, so its filter can be switched off", () => {
    expect(colorDots(new Map(), new Set<NoteColor>(["rose"]))).toHaveLength(8);
  });
});
