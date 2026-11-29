// Filing a note by dragging its row onto a category (ADR 0011). Built on pointer events rather than
// HTML5 drag and drop, which on Windows needs Tauri's own drag and drop handler of the window
// switched off, a WebView option left alone here. Pure helpers; useNotesArea.tsx wires them to the
// window.

/** How far the pointer moves before a press on a row becomes a drag, so a click stays a click. */
export const DRAG_THRESHOLD_PX = 6;
/** The attribute a drop target (a category pill) carries, with the category's ID. */
export const DROP_ATTRIBUTE = "data-category-drop";

export interface Point {
  x: number;
  y: number;
}

/** Whether a press drags at all: the main button of a mouse or a pen. Touch keeps scrolling. */
export function dragsWith(pointerType: string, button: number): boolean {
  return (pointerType === "mouse" || pointerType === "pen") && button === 0;
}

/** Whether the pointer moved far enough from `start` for a drag. */
export function passedThreshold(start: Point, now: Point): boolean {
  return Math.hypot(now.x - start.x, now.y - start.y) >= DRAG_THRESHOLD_PX;
}

/** The category under the pointer: the ID of the nearest drop target around `element`. */
export function dropTargetOf(element: Element | null): string | null {
  const target = element?.closest(`[${DROP_ATTRIBUTE}]`);
  const id = target?.getAttribute(DROP_ATTRIBUTE);
  return id === undefined || id === null || id === "" ? null : id;
}

/** Where the label that follows the pointer sits: beside it, kept inside the window. */
export function ghostPlace(at: Point, size: Point, room: Point): Point {
  const gap = 14;
  return {
    x: Math.max(0, Math.min(at.x + gap, room.x - size.x)),
    y: Math.max(0, Math.min(at.y + gap, room.y - size.y)),
  };
}
