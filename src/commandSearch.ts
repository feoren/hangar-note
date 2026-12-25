// The command search's logic (ADR 0059), without React: which commands a typed text finds, their
// order and groups, the commands used last and where the keys move the choice.
//
// What is typed is compared without upper case and accents ("uberschrift" finds "Überschrift"),
// word by word: every typed word has to start a word of the command, of its keywords or of its
// group. A command that starts with the text comes first, then those with the words in their name,
// then those found by a keyword, and at last those with the text somewhere inside their name.

import type { PaletteKey } from "./shortcuts";

export type CommandGroup = "note" | "general";

/** What the search reads of a command; paletteCommands.tsx adds its icon and what it does. */
export interface CommandText {
  id: string;
  group: CommandGroup;
  label: string;
  /** Other words people look for it with, each one or several words long. */
  keywords: readonly string[];
  /**
   * Only for a typed text: one of possibly hundreds, such as a heading (ADR 0063). Not remembered
   * either, as the next text has another in its place.
   */
  typedOnly?: boolean | undefined;
}

export interface Section<T> {
  kind: "recent" | CommandGroup;
  items: readonly T[];
}

/** How many commands used last the empty field shows. */
export const MAX_RECENT = 5;

/** Letters that Unicode does not take apart into a base and an accent. */
const FOLDED: Readonly<Record<string, string>> = {
  ß: "ss",
  ı: "i",
  ς: "σ",
  ł: "l",
  ø: "o",
  đ: "d",
  æ: "ae",
  œ: "oe",
};

/** `text` for comparing: lower case, without accents. */
export function folded(text: string): string {
  return text
    .toLowerCase()
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replace(/[ßıςłøđæœ]/g, (letter) => FOLDED[letter] ?? letter);
}

function wordsOf(text: string): string[] {
  return folded(text).match(/[\p{L}\p{N}]+/gu) ?? [];
}

/** Whether nothing to look for was typed (only spaces and punctuation count as nothing). */
export function isBlank(query: string): boolean {
  return wordsOf(query).length === 0;
}

/** How well a command fits, 0 the best; `null`: not at all. */
function rank(command: CommandText, words: readonly string[], context: string): number | null {
  const label = wordsOf(command.label);
  const starts = (among: readonly string[]) => (word: string) =>
    among.some((other) => other.startsWith(word));
  if (label.join(" ").startsWith(words.join(" "))) return 0;
  if (words.every(starts(label))) return 1;
  const own = [...label, ...command.keywords.flatMap(wordsOf)];
  // The group's name narrows ("note print"), but alone it finds nothing: it would find it all.
  if (words.some(starts(own)) && words.every(starts([...own, ...wordsOf(context)]))) return 2;
  const inside = label.join(" ");
  return words.every((word) => inside.includes(word)) ? 3 : null;
}

/**
 * The commands to show, in their groups. Nothing typed: the ones used last, then all the others
 * ("This note" before "General"). Typed: what fits, the best first, the group with the best one
 * on top. `contexts` are the groups' names.
 */
export function sectionsFor<T extends CommandText>(
  commands: readonly T[],
  query: string,
  recent: readonly string[],
  contexts: Readonly<Record<CommandGroup, string>>,
): Section<T>[] {
  const words = wordsOf(query);
  if (words.length === 0) {
    const last = recent
      .flatMap((id) => commands.find((command) => command.id === id) ?? [])
      .slice(0, MAX_RECENT);
    const rest = commands.filter(
      (command) => command.typedOnly !== true && !last.includes(command),
    );
    return [
      { kind: "recent" as const, items: last },
      { kind: "note" as const, items: rest.filter((command) => command.group === "note") },
      { kind: "general" as const, items: rest.filter((command) => command.group === "general") },
    ].filter((section) => section.items.length > 0);
  }
  const found = (["note", "general"] as const).map((group) => {
    const items = commands
      .filter((command) => command.group === group)
      .flatMap((command) => {
        const fit = rank(command, words, contexts[group]);
        return fit === null ? [] : [{ command, fit }];
      })
      // Stable: equally good ones keep the order of the menus.
      .sort((a, b) => a.fit - b.fit);
    return {
      best: items[0]?.fit ?? Number.POSITIVE_INFINITY,
      section: { kind: group, items: items.map((item) => item.command) } satisfies Section<T>,
    };
  });
  return found
    .filter(({ section }) => section.items.length > 0)
    .sort((a, b) => a.best - b.best)
    .map(({ section }) => section);
}

/** The commands used last with `id` as the latest. */
export function withRecent(recent: readonly string[], id: string): string[] {
  return [id, ...recent.filter((other) => other !== id)].slice(0, MAX_RECENT);
}

/** The entry a key chooses among `count`; Up and Down wrap at the ends. */
export function movedChoice(
  index: number,
  count: number,
  key: Extract<PaletteKey, "up" | "down" | "first" | "last">,
): number {
  if (count === 0) return -1;
  switch (key) {
    case "first":
      return 0;
    case "last":
      return count - 1;
    case "down":
      return (index + 1) % count;
    case "up":
      return index <= 0 ? count - 1 : index - 1;
  }
}
