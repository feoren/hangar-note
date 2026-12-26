// Callouts (ADR 0078): a quote whose first line is only `[!TIP]` and the like, written as GitHub
// writes it, so every Markdown program still shows a readable quote. Pure; the editor, the preview
// and the menus read the same rule.

/** In the order of GitHub's list. */
export const CALLOUT_KINDS = ["note", "tip", "important", "warning", "caution"] as const;
export type CalloutKind = (typeof CALLOUT_KINDS)[number];

/** The kinds the menus write; the other two are only shown. */
export const INSERTABLE_CALLOUTS = ["tip", "important", "warning"] as const;
export type InsertableCallout = (typeof INSERTABLE_CALLOUTS)[number];

const MARKER = /^\[!(note|tip|important|warning|caution)\][ \t]*$/i;

/** The kind a quote's first line (without its `>`) names, `null` for a plain quote. */
export function calloutKind(content: string): CalloutKind | null {
  const found = MARKER.exec(content)?.[1]?.toLowerCase();
  return CALLOUT_KINDS.find((kind) => kind === found) ?? null;
}

/** How many characters of `line` belong to the quote (`>` and its blank), `null` for none. */
export function quotePrefix(line: string): number | null {
  const found = /^ {0,3}>[ \t]?/.exec(line);
  return found === null ? null : found[0].length;
}

/** The kind a whole line opens (`> [!TIP]`), `null` for any other line. */
export function calloutLine(line: string): CalloutKind | null {
  const prefix = quotePrefix(line);
  return prefix === null ? null : calloutKind(line.slice(prefix));
}

/** The line without a callout's `[!TIP]`, which names no note and belongs in no excerpt. */
export function withoutCalloutMark(line: string): string {
  return calloutLine(line) === null ? line : "";
}

export function calloutMarker(kind: CalloutKind): string {
  return `> [!${kind.toUpperCase()}]`;
}

/** What Enter does inside a callout; `null`: the editor's usual Enter. */
export type CalloutEnter = "continue" | "leave" | null;

/**
 * Enter at `column` of the callout's line `line`: the box goes on with a new quoted line; on an
 * empty last line it ends instead. A list or a quote inside the box keeps its own Enter.
 */
export function calloutEnter(line: string, column: number, last: boolean): CalloutEnter {
  const prefix = quotePrefix(line);
  if (prefix === null || column < prefix) return null;
  const content = line.slice(prefix);
  if (content.trim() === "") return last ? "leave" : "continue";
  return /^\s*(?:[-*+]|\d+[.)])(?:\s|$)|^\s*>|^\s*(?:`{3}|~{3})/.test(content) ? null : "continue";
}

/**
 * The lines of a new callout around `lines` (the lines it takes the place of): their text goes
 * into the box, an empty place gets an empty line to write in.
 */
export function calloutBlock(kind: CalloutKind, lines: readonly string[]): string {
  const body = lines.every((line) => line.trim() === "")
    ? ["> "]
    : lines.map((line) => (line === "" ? ">" : `> ${line}`));
  return [calloutMarker(kind), ...body].join("\n");
}
