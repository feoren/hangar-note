import { describe, expect, it } from "vitest";

import {
  clampWidth,
  imageName,
  splitWidth,
  widthBounds,
  widthChange,
  widthForKey,
} from "./imageWidth";

/** The alternative text after a change of its width. */
const changed = (alt: string, width: number | null, inTable = false) => {
  const { from, insert } = widthChange(alt, width, inTable);
  return alt.slice(0, from) + insert;
};

describe("the width in an alternative text", () => {
  it("is a whole number in range at the very end", () => {
    expect(splitWidth("Cat|400")).toEqual({ name: "Cat", width: 400 });
    expect(splitWidth("|400")).toEqual({ name: "", width: 400 });
    expect(splitWidth("Cat|40").width).toBe(40);
    expect(splitWidth("Cat|4000").width).toBe(4000);
    expect(splitWidth("a|b|99")).toEqual({ name: "a|b", width: 99 });
    // A bar in a table is escaped.
    expect(splitWidth("Cat\\|400")).toEqual({ name: "Cat", width: 400 });
  });

  it("is anything else but a width where it has another form", () => {
    for (const alt of [
      "Cat",
      "400",
      "Cat|39",
      "Cat|4001",
      "Cat|0400",
      "Cat|400 ",
      "Cat|4e2",
      "|",
    ]) {
      expect(splitWidth(alt), alt).toEqual({ name: alt, width: null });
      expect(imageName(alt)).toBe(alt);
    }
  });

  it("changes without touching the name", () => {
    expect(changed("Cat", 300)).toBe("Cat|300");
    expect(changed("Cat|400", 300)).toBe("Cat|300");
    expect(changed("", 300)).toBe("|300");
    expect(changed("Cat|x", 300)).toBe("Cat|x|300");
    expect(changed("Cat", 300, true)).toBe("Cat\\|300");
    expect(changed("Cat\\|400", 300, true)).toBe("Cat\\|300");
  });

  it("goes as a whole, so the size is automatic again", () => {
    expect(changed("Cat|400", null)).toBe("Cat");
    expect(changed("|400", null)).toBe("");
    expect(changed("Cat|300|400", null)).toBe("Cat");
    expect(changed("Cat", null)).toBe("Cat");
  });
});

describe("the range of a width", () => {
  it("ends at the image's own size and at the text", () => {
    expect(widthBounds(960, 600.5)).toEqual({ min: 40, max: 600 });
    expect(widthBounds(200, 600)).toEqual({ min: 40, max: 200 });
    expect(widthBounds(9000, 9000)).toEqual({ min: 40, max: 4000 });
  });

  it("is none for an image too small to choose", () => {
    expect(widthBounds(40, 600)).toBeNull();
    expect(widthBounds(0, 600)).toBeNull();
  });

  it("is walked with the keys and never left on the way", () => {
    const bounds = { min: 40, max: 300 };
    expect(widthForKey("ArrowRight", false, 100, bounds)).toBe(110);
    expect(widthForKey("ArrowLeft", true, 100, bounds)).toBe(50);
    expect(widthForKey("Home", false, 100, bounds)).toBe(40);
    expect(widthForKey("End", false, 100, bounds)).toBe(300);
    expect(widthForKey("a", false, 100, bounds)).toBeNull();
    expect(clampWidth(35, bounds, 45)).toBe(40);
    expect(clampWidth(340, bounds, 290)).toBe(300);
    expect(clampWidth(99.6, bounds, 290)).toBe(100);
  });

  it("does not widen a tall image that is made narrower", () => {
    const bounds = { min: 40, max: 64 };
    expect(clampWidth(20, bounds, 30)).toBe(30);
    expect(clampWidth(31, bounds, 30)).toBe(40);
    expect(clampWidth(50, bounds, 30)).toBe(50);
  });
});
