// Earlier versions of a note (ADR 0019), the pure part of their page: which versions it shows,
// what each one's mark says, and how a version differs from the note as it is now, line by line.
// The difference is a longest common subsequence of lines, bounded so a long note never holds up
// the window: the lines both texts start and end with are set aside first, and a middle part
// larger than MAX_DIFF_CELLS is not compared at all (the version is then shown as it was).

import type { MessageKey } from "./i18n";

/** Why a version was kept (`VersionKind` in history.rs). */
export type VersionKind = "edit" | "cut" | "restore" | "outside";

/** One earlier version as the backend lists it (`VersionRow` in history.rs). */
export interface VersionRow {
  /** `<millis>-<letter>`; opaque for the window. */
  id: string;
  /** When it was kept, in ms since the epoch. */
  at: number;
  kind: VersionKind;
  bytes: number;
  /**
   * The first line with text, cut short; `null` where it is not known without opening the version
   * (a team note's, ADR 0023).
   */
  preview: string | null;
  /** It holds exactly the note's text as it is now. */
  same: boolean;
}

/** A note's earlier versions with its text now (`NoteVersions` in service.rs). */
export interface NoteVersions {
  title: string;
  text: string;
  /** The note's version now: bringing one back hands it back as `expected`. */
  version: string;
  onDesktop: boolean;
  /** New versions are kept (the setting). */
  enabled: boolean;
  versions: VersionRow[];
}

/** One version's text for its preview (`VersionText` in vault/versions.rs). */
export interface VersionText {
  text: string;
  /**
   * A team version Hangar marks as sealed with an old key it never learned (ADR 0023): shown,
   * never brought back. Always `false` for private notes and solo vaults.
   */
  oldKey: boolean;
}

/** How many versions are kept and their size (`HistorySummary` in history.rs). */
export interface VersionsSummary {
  count: number;
  bytes: number;
}

/** The versions worth showing, newest first: one that holds the text as it is now adds nothing. */
export function shownVersions(rows: readonly VersionRow[]): VersionRow[] {
  return rows.filter((row) => !row.same).sort((a, b) => b.at - a.at);
}

/** The mark beside a version, `null` for one kept while writing (the usual kind). */
export function kindLabel(kind: VersionKind): MessageKey | null {
  switch (kind) {
    case "cut":
      return "versions.kindCut";
    case "restore":
      return "versions.kindRestore";
    case "outside":
      return "versions.kindOutside";
    case "edit":
      return null;
  }
}

/** One line of the difference: in both, only in the version (comes back), only now (goes). */
export type DiffLine = { kind: "same" | "back" | "gone"; text: string };

/** A run of unchanged lines folded away, or a line. */
export type DiffItem = DiffLine | { kind: "fold"; count: number };

/** At most this many cells of the comparison table (lines now × lines of the version). */
export const MAX_DIFF_CELLS = 2_000_000;

function lines(text: string): string[] {
  return text === "" ? [] : text.split(/\r?\n/u);
}

/**
 * How `version` differs from `now`, line by line, in the version's order: lines in both, lines
 * only in the version (they come back when it is restored) and lines only in the text now (they
 * go). `null` when the part that differs is too large to compare (`MAX_DIFF_CELLS`).
 */
export function lineDiff(now: string, version: string): DiffLine[] | null {
  const a = lines(now);
  const b = lines(version);
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start += 1;
  let end = 0;
  while (
    end < a.length - start &&
    end < b.length - start &&
    a[a.length - 1 - end] === b[b.length - 1 - end]
  ) {
    end += 1;
  }
  const midA = a.slice(start, a.length - end);
  const midB = b.slice(start, b.length - end);
  const n = midA.length;
  const m = midB.length;
  if (n * m > MAX_DIFF_CELLS) return null;
  // table[i * (m + 1) + j]: the longest common subsequence of midA[i..] and midB[j..]. Its values
  // never exceed min(n, m), which the cell bound keeps far below 65 536.
  const width = m + 1;
  const table = new Uint16Array((n + 1) * width);
  for (let i = n - 1; i >= 0; i -= 1) {
    for (let j = m - 1; j >= 0; j -= 1) {
      table[i * width + j] =
        midA[i] === midB[j]
          ? (table[(i + 1) * width + j + 1] ?? 0) + 1
          : Math.max(table[(i + 1) * width + j] ?? 0, table[i * width + j + 1] ?? 0);
    }
  }
  const out: DiffLine[] = b.slice(0, start).map((text) => ({ kind: "same", text }));
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    const textA = midA[i];
    const textB = midB[j];
    if (textA !== undefined && textB !== undefined && textA === textB) {
      out.push({ kind: "same", text: textA });
      i += 1;
      j += 1;
    } else if (
      textA !== undefined &&
      (textB === undefined || (table[(i + 1) * width + j] ?? 0) >= (table[i * width + j + 1] ?? 0))
    ) {
      out.push({ kind: "gone", text: textA });
      i += 1;
    } else if (textB !== undefined) {
      out.push({ kind: "back", text: textB });
      j += 1;
    }
  }
  for (const text of b.slice(b.length - end)) out.push({ kind: "same", text });
  return out;
}

/** How many lines come back and how many go. */
export function diffCounts(diff: readonly DiffLine[]): { back: number; gone: number } {
  let back = 0;
  let gone = 0;
  for (const line of diff) {
    if (line.kind === "back") back += 1;
    else if (line.kind === "gone") gone += 1;
  }
  return { back, gone };
}

/**
 * The difference with long runs of unchanged lines folded: `context` lines stay on each side of a
 * change, a run that would hide fewer than two lines stays as it is.
 */
export function foldUnchanged(diff: readonly DiffLine[], context: number): DiffItem[] {
  const out: DiffItem[] = [];
  let run: DiffLine[] = [];
  const flush = (atStart: boolean, atEnd: boolean) => {
    const keepBefore = atStart ? 0 : context;
    const keepAfter = atEnd ? 0 : context;
    const hidden = run.length - keepBefore - keepAfter;
    if (hidden < 2) {
      out.push(...run);
    } else {
      out.push(...run.slice(0, keepBefore));
      out.push({ kind: "fold", count: hidden });
      out.push(...run.slice(run.length - keepAfter));
    }
    run = [];
  };
  let seenChange = false;
  for (const line of diff) {
    if (line.kind === "same") {
      run.push(line);
      continue;
    }
    if (run.length > 0) flush(!seenChange, false);
    seenChange = true;
    out.push(line);
  }
  if (run.length > 0) {
    // Nothing changed at all: everything stays visible, folding would hide the whole text.
    if (seenChange) flush(false, true);
    else out.push(...run);
  }
  return out;
}

/** "1.2 MB", "340 kB", "12 bytes" in the UI language, for the settings. */
export function formatBytes(bytes: number, language: string): string {
  if (bytes < 1000) {
    return new Intl.NumberFormat(language, { style: "unit", unit: "byte" }).format(bytes);
  }
  const [value, unit] =
    bytes < 1_000_000 ? [bytes / 1000, "kilobyte"] : [bytes / 1_000_000, "megabyte"];
  return new Intl.NumberFormat(language, {
    style: "unit",
    unit,
    maximumFractionDigits: value < 10 ? 1 : 0,
  }).format(value);
}

/** "29 Nov 2026, 14:32" in the UI language: when a version was kept, in full. */
export function versionStamp(at: number, language: string): string {
  return new Intl.DateTimeFormat(language, { dateStyle: "medium", timeStyle: "short" }).format(
    new Date(at),
  );
}
