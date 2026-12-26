// The name a saved search starts with (ADR 0061): its text on one line, cut to the limit of a
// name. Pure.

import { MAX_CATEGORY_NAME_LENGTH } from "./categories";

export function suggestedSearchName(query: string): string {
  const line = query.replace(/\s+/gu, " ").trim();
  // By characters, not UTF-16 units, so no emoji is cut in half.
  return Array.from(line).slice(0, MAX_CATEGORY_NAME_LENGTH).join("").trimEnd();
}
