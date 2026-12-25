// Moving a task on the calendar (ADR 0062) as explicit states: a press that becomes a drag after
// a few pixels, or a task picked up with the keyboard. Pure; the page feeds it the events and does
// what a drop says.

import { addDays, parseIso } from "./dueDates";

/** How far a press moves before it is a drag and no longer a click. */
export const DRAG_THRESHOLD_PX = 5;

export type CalendarMove<T> =
  | { kind: "idle" }
  | { kind: "pressed"; item: T; from: string; x: number; y: number }
  | { kind: "dragging"; item: T; from: string; target: string | null }
  | { kind: "carrying"; item: T; from: string; target: string };

export const IDLE = { kind: "idle" } as const;

export function press<T>(item: T, from: string, x: number, y: number): CalendarMove<T> {
  return { kind: "pressed", item, from, x, y };
}

export function pickUp<T>(item: T, from: string): CalendarMove<T> {
  return { kind: "carrying", item, from, target: from };
}

/** The pointer moved to `x`, `y`, over the day `over` (`null`: over none). */
export function pointerAt<T>(
  move: CalendarMove<T>,
  x: number,
  y: number,
  over: string | null,
): CalendarMove<T> {
  if (move.kind === "dragging") return { ...move, target: over };
  if (move.kind !== "pressed") return move;
  if (Math.hypot(x - move.x, y - move.y) < DRAG_THRESHOLD_PX) return move;
  return { kind: "dragging", item: move.item, from: move.from, target: over };
}

/** A carried task's target `days` further; it stays at the calendar's ends. */
export function carryBy<T>(move: CalendarMove<T>, days: number): CalendarMove<T> {
  if (move.kind !== "carrying") return move;
  const target = addDays(move.target, days);
  return parseIso(target) === null ? move : { ...move, target };
}

/** Where a drag or a carried task is dropped; `null` for no day or the day it came from. */
export function dropOf<T>(move: CalendarMove<T>): { item: T; day: string } | null {
  if (move.kind !== "dragging" && move.kind !== "carrying") return null;
  if (move.target === null || move.target === move.from) return null;
  return { item: move.item, day: move.target };
}
