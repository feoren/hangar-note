// Where a dragged note lands among the notes side by side (ADR 0071): a layout's zone in the bar at
// the top, else the pane under the pointer. A note not shown yet splits that pane near its edge; one
// that shows already only changes places, since a split would leave the place it came from empty.
// After Hangar's src/useSessionDrag.ts (MIT, same owner). Read from the page as it is drawn, so the
// target is always what the person sees: `data-panes` marks the area, `data-snap-layout` a
// layout's little picture (SnapBar.tsx).

import type { Point } from "./categoryDrag";
import { fitsArea, ratiosFor, ratiosInArea, type PaneRatios } from "./paneRatios";
import {
  isLayoutId,
  splitAt,
  zoneAt,
  zoneRect,
  type LayoutId,
  type Ratios,
  type SnapTarget,
} from "./snapLayouts";

export interface PaneAim {
  /** The pointer is over the notes side by side: the bar with the layouts shows. */
  over: boolean;
  target: SnapTarget | null;
}

export const NO_AIM: PaneAim = { over: false, target: null };

export interface PanesShown {
  layout: LayoutId;
  /** The zone that shows alone while the window has no room for the others, else `null`. */
  alone: number | null;
  /** The zone of the dragged note while it shows already, else `null`. */
  own: number | null;
  /** The pane dragged by its head, `null` for a row of the list. */
  head: number | null;
  /** The positions chosen for every layout. */
  ratios: PaneRatios;
}

/** Whether the area is there at all: only then a row drags for its sake. */
export function panesDrawn(): boolean {
  return document.querySelector("[data-panes]") !== null;
}

/** The point as shares of `rect`, `null` outside of it or while it has no size. */
function sharesIn(rect: DOMRect, at: Point): Point | null {
  if (!(rect.width > 0) || !(rect.height > 0)) return null;
  const x = (at.x - rect.left) / rect.width;
  const y = (at.y - rect.top) / rect.height;
  return x >= 0 && x <= 1 && y >= 0 && y <= 1 ? { x, y } : null;
}

/** The target of a point over the panes themselves, as shares of the area. */
export function paneTarget(
  at: Point,
  shown: Pick<PanesShown, "layout" | "alone" | "own">,
  drawn: Ratios,
  fits: (layout: LayoutId) => boolean,
): SnapTarget | null {
  const { layout, alone, own } = shown;
  const zone = alone ?? zoneAt(layout, at.x, at.y, drawn);
  // Over its own pane a note stays where it is.
  if (zone === null || zone === own) return null;
  if (alone !== null || own !== null) return { layout, zone };
  const rect = zoneRect(layout, zone, drawn);
  const split = splitAt(layout, zone, (at.x - rect.x) / rect.width, (at.y - rect.y) / rect.height);
  return split !== null && fits(split.layout) ? split : { layout, zone };
}

/** What a drag at `at` (window coordinates) aims for. */
export function aimAt(at: Point, shown: PanesShown): PaneAim {
  const rect = document.querySelector("[data-panes]")?.getBoundingClientRect();
  const inside = rect === undefined ? null : sharesIn(rect, at);
  if (rect === undefined || inside === null) return NO_AIM;
  const under =
    typeof document.elementFromPoint === "function" ? document.elementFromPoint(at.x, at.y) : null;
  // Still on its own head: a hand that trembles, not a drag to somewhere.
  const head = under?.closest(".hangar-head")?.closest("[data-pane]")?.getAttribute("data-pane");
  if (shown.head !== null && head === String(shown.head)) return NO_AIM;
  const thumb = under?.closest("[data-snap-layout]") ?? null;
  const layout = thumb?.getAttribute("data-snap-layout");
  if (thumb !== null && isLayoutId(layout)) {
    const share = sharesIn(thumb.getBoundingClientRect(), at);
    const zone =
      share === null ? null : zoneAt(layout, share.x, share.y, ratiosFor(shown.ratios, layout));
    return { over: true, target: zone === null ? null : { layout, zone } };
  }
  // Between the pictures nothing is meant yet.
  if (under !== null && under.closest(".snap-bar") !== null) return { over: true, target: null };
  const area = { width: rect.width, height: rect.height };
  const inArea = (each: LayoutId) => ratiosInArea(each, ratiosFor(shown.ratios, each), area);
  return {
    over: true,
    target: paneTarget(inside, shown, inArea(shown.layout), (each) =>
      fitsArea(each, inArea(each), area),
    ),
  };
}
