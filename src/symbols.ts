// The signs a note can carry before its title (ADR 0079): which there are, how they are grouped
// and what they are called. The drawings are symbolIcons.tsx; the backend holds the same list of
// names (marks.rs) and keeps a name it does not know without showing it.

import type { MessageKey } from "./i18n";
import names from "./symbols.json";

export const SYMBOL_GROUPS = [
  {
    key: "work",
    title: "symbol.groupWork",
    symbols: ["briefcase", "chart", "code", "tool", "people", "calendar"],
  },
  {
    key: "daily",
    title: "symbol.groupDaily",
    symbols: ["home", "cart", "cup", "heart", "car", "plane"],
  },
  {
    key: "mark",
    title: "symbol.groupMark",
    symbols: ["star", "flag", "bulb", "question", "alert", "clock"],
  },
  {
    key: "things",
    title: "symbol.groupThings",
    symbols: ["book", "money", "gift", "music", "key", "leaf"],
  },
] as const satisfies readonly {
  key: string;
  title: MessageKey;
  symbols: readonly string[];
}[];

export type NoteSymbol = (typeof SYMBOL_GROUPS)[number]["symbols"][number];

/** How many stand in a row of the picker: a group a row. */
export const SYMBOL_COLUMNS = 6;

export const SYMBOLS: readonly NoteSymbol[] = SYMBOL_GROUPS.flatMap((group) => [...group.symbols]);

/** The name shared with the backend (`symbols.json`). */
export const SHARED_SYMBOL_NAMES: readonly string[] = names;

export const symbolName = (symbol: NoteSymbol): MessageKey => `symbol.${symbol}`;

/** `null` for no symbol and for a name of a newer version. */
export function symbolOf(value: unknown): NoteSymbol | null {
  return SYMBOLS.find((symbol) => symbol === value) ?? null;
}

/** Where an arrow, Home or End moves the choice among `count` in rows of [`SYMBOL_COLUMNS`]. */
export function symbolStep(key: string, index: number, count: number): number | null {
  const within = (next: number) => (next < 0 || next >= count ? index : next);
  switch (key) {
    case "ArrowLeft":
      return within(index - 1);
    case "ArrowRight":
      return within(index + 1);
    case "ArrowUp":
      return within(index - SYMBOL_COLUMNS);
    case "ArrowDown":
      // Below the last row lies "No symbol", the last of all.
      return index + SYMBOL_COLUMNS < count ? index + SYMBOL_COLUMNS : count - 1;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}
