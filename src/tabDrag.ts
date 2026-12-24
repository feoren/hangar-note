// Moving a tab along its strip (ADR 0043): where it would land and how the others make room. Pure
// numbers in px, so NoteTabs.tsx only measures and draws.

/** A tab's place in the strip. */
export interface TabBox {
  left: number;
  width: number;
}

/** How far the pointer moves before a press on a tab is a drag and no click. */
export const DRAG_START_PX = 5;

const right = (box: TabBox) => box.left + box.width;

/** `shift` kept so that the tab `from` stays between the first and the last tab's place. */
export function clampShift(boxes: readonly TabBox[], from: number, shift: number): number {
  const [own, first, last] = [boxes[from], boxes[0], boxes[boxes.length - 1]];
  if (!own || !first || !last) return 0;
  return Math.min(right(last) - right(own), Math.max(first.left - own.left, shift));
}

/** Where the tab `from` lands: it passes a neighbor once its front edge is over that one's middle. */
export function dropIndex(boxes: readonly TabBox[], from: number, shift: number): number {
  const own = boxes[from];
  if (!own) return from;
  let to = from;
  boxes.forEach((box, at) => {
    const middle = box.left + box.width / 2;
    if (at > from && right(own) + shift > middle) to = Math.max(to, at);
    if (at < from && own.left + shift < middle) to = Math.min(to, at);
  });
  return to;
}

/** How far the tab `at` moves aside while the tab `from` hovers over the place `to`. */
export function makeRoom(boxes: readonly TabBox[], from: number, to: number, at: number): number {
  const [own, first, second] = [boxes[from], boxes[0], boxes[1]];
  if (!own || !first || !second) return 0;
  const span = own.width + (second.left - right(first));
  if (at > from && at <= to) return -span;
  if (at < from && at >= to) return span;
  return 0;
}

/** `rows` with the one at `from` moved to `to`. */
export function movedTo<T>(rows: readonly T[], from: number, to: number): T[] {
  const next = [...rows];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}
