// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import {
  DRAG_THRESHOLD_PX,
  dragsWith,
  dropTargetOf,
  ghostPlace,
  passedThreshold,
} from "./categoryDrag";

describe("drag", () => {
  it("starts only with the main button of a mouse or a pen", () => {
    expect(dragsWith("mouse", 0)).toBe(true);
    expect(dragsWith("pen", 0)).toBe(true);
    expect(dragsWith("mouse", 2)).toBe(false);
    expect(dragsWith("touch", 0)).toBe(false);
  });

  it("keeps a small wobble a click", () => {
    const start = { x: 10, y: 10 };
    expect(passedThreshold(start, { x: 13, y: 13 })).toBe(false);
    expect(passedThreshold(start, { x: 10 + DRAG_THRESHOLD_PX, y: 10 })).toBe(true);
  });

  it("finds the category around the element under the pointer", () => {
    const pill = document.createElement("button");
    pill.setAttribute("data-category-drop", "c1");
    const dot = document.createElement("span");
    pill.append(dot);
    document.body.append(pill);
    expect(dropTargetOf(dot)).toBe("c1");
    expect(dropTargetOf(pill)).toBe("c1");
    expect(dropTargetOf(document.body)).toBeNull();
    expect(dropTargetOf(null)).toBeNull();
    pill.remove();
  });

  it("keeps the label inside the window", () => {
    const size = { x: 100, y: 20 };
    const room = { x: 400, y: 300 };
    expect(ghostPlace({ x: 10, y: 10 }, size, room)).toEqual({ x: 24, y: 24 });
    expect(ghostPlace({ x: 390, y: 295 }, size, room)).toEqual({ x: 300, y: 280 });
  });
});
