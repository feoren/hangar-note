import { describe, expect, it } from "vitest";

import { clampShift, dropIndex, makeRoom, movedTo } from "./tabDrag";

const boxes = [0, 102, 204].map((left) => ({ left, width: 100 }));

describe("moving a tab", () => {
  it("lands behind a neighbor once its front edge passes that one's middle", () => {
    expect(dropIndex(boxes, 0, 51)).toBe(0);
    expect(dropIndex(boxes, 0, 53)).toBe(1);
    expect(dropIndex(boxes, 0, 204)).toBe(2);
    expect(dropIndex(boxes, 2, -51)).toBe(2);
    expect(dropIndex(boxes, 2, -53)).toBe(1);
    expect(dropIndex(boxes, 2, -204)).toBe(0);
  });

  it("stays within the strip", () => {
    expect(clampShift(boxes, 1, 500)).toBe(102);
    expect(clampShift(boxes, 1, -500)).toBe(-102);
    expect(clampShift(boxes, 1, 30)).toBe(30);
  });

  it("moves only the tabs between the old and the new place aside", () => {
    const aside = (from: number, to: number) => boxes.map((_, at) => makeRoom(boxes, from, to, at));
    expect(aside(0, 1)).toEqual([0, -102, 0]);
    expect(aside(2, 0)).toEqual([102, 102, 0]);
    expect(aside(1, 1)).toEqual([0, 0, 0]);
  });

  it("puts the tab at its new place", () => {
    expect(movedTo(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
    expect(movedTo(["a", "b", "c"], 2, 0)).toEqual(["c", "a", "b"]);
  });
});
