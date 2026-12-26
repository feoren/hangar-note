import { describe, expect, it } from "vitest";

import { paneTarget, type PanesShown } from "./paneAim";
import { DEFAULT_RATIOS, type LayoutId } from "./snapLayouts";

const shown = (
  layout: LayoutId,
  alone: number | null = null,
  own: number | null = null,
): PanesShown => ({ layout, alone, own, head: null, ratios: {} });
const aim = (
  layout: LayoutId,
  x: number,
  y: number,
  fits = true,
  alone: number | null = null,
  own: number | null = null,
) => paneTarget({ x, y }, shown(layout, alone, own), DEFAULT_RATIOS[layout], () => fits);

describe("where a dragged note lands", () => {
  it("takes the pane in its middle and splits it near an edge", () => {
    expect(aim("single", 0.5, 0.5)).toEqual({ layout: "single", zone: 0 });
    expect(aim("single", 0.95, 0.5)).toEqual({ layout: "pair", zone: 1 });
    expect(aim("single", 0.05, 0.5)).toEqual({ layout: "pair", zone: 0 });
    expect(aim("pair", 0.75, 0.5)).toEqual({ layout: "pair", zone: 1 });
    expect(aim("pair", 0.75, 0.95)).toEqual({ layout: "mainStack", zone: 2 });
    expect(aim("quad", 0.99, 0.99)).toEqual({ layout: "quad", zone: 3 });
  });

  it("never splits into panes the window has no room for", () => {
    expect(aim("single", 0.95, 0.5, false)).toEqual({ layout: "single", zone: 0 });
  });

  it("means the one pane in sight while the others have no room", () => {
    expect(aim("quad", 0.1, 0.1, true, 2)).toEqual({ layout: "quad", zone: 2 });
  });

  it("changes places with every part of another pane when the note shows already", () => {
    for (const [x, y] of [
      [0.99, 0.5],
      [0.75, 0.01],
      [0.75, 0.99],
      [0.51, 0.5],
    ] as const) {
      expect(aim("pair", x, y, true, null, 0)).toEqual({ layout: "pair", zone: 1 });
    }
    expect(aim("quad", 0.1, 0.1, true, 2, 0)).toEqual({ layout: "quad", zone: 2 });
  });

  it("means nothing over the note's own pane", () => {
    expect(aim("pair", 0.01, 0.5, true, null, 0)).toBeNull();
    expect(aim("single", 0.99, 0.5, true, null, 0)).toBeNull();
    expect(aim("pair", 0.9, 0.5, true, 0, 0)).toBeNull();
  });

  it("means nothing outside of the area", () => {
    expect(aim("pair", 1.2, 0.5)).toBeNull();
  });
});
