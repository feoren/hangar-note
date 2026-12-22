import { describe, expect, it } from "vitest";

import { type NoteColor } from "./colors";
import { colorDots } from "./sidebarColors";

describe("colorDots", () => {
  it("has the colors that notes have, fixed ones first, then the own ones", () => {
    const dots = colorDots(
      new Map<NoteColor, number>([
        // No longer in the palette, but a note still has it.
        ["#000001", 1],
        ["#1188aa", 2],
        ["sky", 3],
        ["teal", 4],
        ["lemon", 1],
      ]),
      new Set(),
      [{ color: "#1188aa", name: "" }],
    );
    expect(dots).toEqual([
      { color: "lemon", count: 1 },
      { color: "sky", count: 3 },
      { color: "teal", count: 4 },
      { color: "#1188aa", count: 2 },
      { color: "#000001", count: 1 },
    ]);
  });

  it("has none while there is nothing to filter", () => {
    expect(colorDots(new Map(), new Set())).toEqual([]);
    expect(colorDots(new Map<NoteColor, number>([["sky", 0]]), new Set())).toEqual([]);
  });

  it("stays for a chosen color that no shown note uses, so its filter can be switched off", () => {
    expect(colorDots(new Map(), new Set<NoteColor>(["rose"]))).toEqual([
      { color: "rose", count: 0 },
    ]);
  });
});
