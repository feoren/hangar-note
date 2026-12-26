// Where a pane is drawn (ADR 0071): its zone as shares of the area, inset by the gaps between the
// framed panes. One place for the panes, the frame that shows where a note lands and the splitters.

import { zoneRect, type LayoutId, type Ratios } from "./snapLayouts";

/** To the area's edge, and half of the gap between two panes (px), as Hangar's panes have them. */
export const OUTER = 6;
export const INNER = 3;

export interface PaneBox {
  left: string;
  top: string;
  width: string;
  height: string;
}

const WHOLE = 0.999;

function side(from: number, size: number): { start: string; length: string } {
  const before = from === 0 ? OUTER : INNER;
  const after = from + size >= WHOLE ? OUTER : INNER;
  return {
    start: `calc(${String(from * 100)}% + ${String(before)}px)`,
    length: `calc(${String(size * 100)}% - ${String(before + after)}px)`,
  };
}

export function paneBox(layout: LayoutId, zone: number, ratios: Ratios): PaneBox {
  const rect = zoneRect(layout, zone, ratios);
  const across = side(rect.x, rect.width);
  const down = side(rect.y, rect.height);
  return { left: across.start, width: across.length, top: down.start, height: down.length };
}
