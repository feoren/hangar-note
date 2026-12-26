// What "Move into its own note" takes out of a text (ADR 0075): the selection, or without one the
// section under the heading the cursor stands below. Pure.

import { textLinks } from "./links";
import { titleFromText } from "./notes";

export interface SplitParts {
  before: string;
  moved: string;
  after: string;
  /** From the first heading or line of what moves; empty when it has no words. */
  title: string;
}

/** The headings of `lines` outside fenced code: line index and level. */
function headings(lines: readonly string[]): { line: number; level: number }[] {
  const found: { line: number; level: number }[] = [];
  let fence: string | null = null;
  lines.forEach((text, line) => {
    const mark = /^ {0,3}(`{3,}(?![^`]*`)|~{3,})/.exec(text)?.[1];
    if (mark !== undefined) {
      if (fence === null) fence = mark;
      else if (mark.startsWith(fence)) fence = null;
      return;
    }
    const level = fence === null ? /^ {0,3}(#{1,6})(?:\s|$)/.exec(text)?.[1]?.length : undefined;
    if (level !== undefined) found.push({ line, level });
  });
  return found;
}

/** The section the cursor at `at` stands in, from its heading to the next of its rank. */
function sectionAt(text: string, at: number): { from: number; to: number } | null {
  const lines = text.split("\n");
  const cursor = text.slice(0, at).split("\n").length - 1;
  const all = headings(lines);
  const own = all.filter(({ line }) => line <= cursor).pop();
  if (own === undefined) return null;
  const next = all.find(({ line, level }) => line > own.line && level <= own.level);
  const start = (line: number) =>
    lines.slice(0, line).reduce((sum, each) => sum + each.length + 1, 0);
  return { from: start(own.line), to: next === undefined ? text.length : start(next.line) - 1 };
}

/** A selection wholly inside a `[[...]]` or cutting into one would break the link. */
function cutsLink(text: string, at: number): boolean {
  return textLinks(text).some((link) => at > link.from - 2 && at < link.to + 2);
}

/**
 * The parts of `text` (LF) for the selection `from` to `to`; `null` when there is nothing to take:
 * no words selected and no heading above the cursor, or an end inside a link.
 */
export function splitParts(text: string, from: number, to: number): SplitParts | null {
  let range = from < to ? { from, to } : sectionAt(text, from);
  if (range === null || cutsLink(text, range.from) || cutsLink(text, range.to)) return null;
  const inside = text.slice(range.from, range.to);
  // Empty lines at either end stay where they are.
  const lead = /^(?:[ \t]*\n)*/.exec(inside)?.[0].length ?? 0;
  const trail = inside.length - inside.trimEnd().length;
  range = { from: range.from + lead, to: range.to - trail };
  if (range.to <= range.from) return null;
  const moved = text.slice(range.from, range.to);
  return {
    before: text.slice(0, range.from),
    moved,
    after: text.slice(range.to),
    title: titleFromText(moved) ?? "",
  };
}
