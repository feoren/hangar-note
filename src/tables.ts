// GFM tables as text (ADR 0060): reading a row, aligning the columns, changing rows and columns.
// The note stays plain Markdown; this module only rewrites lines. Pure functions.

export type Align = "none" | "left" | "center" | "right";

export interface Table {
  /** The blanks before the header, kept on every line. */
  indent: string;
  aligns: readonly Align[];
  /** The header first, then the body. A row may hold fewer or more cells than there are columns. */
  rows: readonly (readonly string[])[];
}

/** A longer table is left as typed: rewriting it on every step would be felt. */
export const MAX_TABLE_CHARS = 32_000;
/** A longer cell does not push the whole column out to its length. */
const MAX_PAD = 40;
const MIN_WIDTH = 3;

interface Segment {
  from: number;
  to: number;
}

/** Only spaces and tabs pad a cell: a non-breaking space or U+FEFF is part of its text. */
const trimStart = (text: string) => text.replace(/^[ \t]+/, "");
const trim = (text: string) => trimStart(text).replace(/(?<![ \t])[ \t]+$/, "");

/**
 * The places of the bars that split the line. A backslash right before one makes it text, however
 * many stand there: so the preview (markdown-it) reads a row.
 */
export function bars(line: string): number[] {
  const found: number[] = [];
  for (let at = 0; at < line.length; at += 1) {
    if (line[at] === "|" && line[at - 1] !== "\\") found.push(at);
  }
  return found;
}

/** Whether the line can be a row: it has a bar that splits. */
export function isRow(line: string): boolean {
  return bars(line).length > 0;
}

/** Where each cell of a row lies, without the outer bars. */
function segments(line: string): Segment[] {
  const cuts = bars(line);
  const leading = trimStart(line).startsWith("|");
  const starts = [...(leading ? [] : [0]), ...cuts.map((cut) => cut + 1)];
  const found = starts.map((from) => ({
    from,
    to: cuts.find((cut) => cut >= from) ?? line.length,
  }));
  const last = found.at(-1);
  if (cuts.length > 0 && last !== undefined && trim(line.slice(last.from)) === "") found.pop();
  return found;
}

/**
 * A row cut into its cells as drawn: each stretch up to and with the bar that closes it, the first
 * with the opening bar. A click left of a cell's text so lands behind the bar before it, which is
 * in the same cell. `content` is the text without the blanks around it; in an empty cell it is the
 * place behind the first blank.
 */
export function drawnCells(line: string): { from: number; to: number; content: Segment }[] {
  const all = segments(line);
  const ends = all.map(({ to }, index) => (index === all.length - 1 ? line.length : to + 1));
  return ends.map((to, column) => ({
    from: ends[column - 1] ?? 0,
    to,
    content: cellSpan(line, column),
  }));
}

export function splitRow(line: string): string[] {
  return segments(line).map(({ from, to }) => trim(line.slice(from, to)));
}

/** Where the content of cell `column` lies; an empty one has its place behind the first blank. */
export function cellSpan(line: string, column: number): Segment {
  const all = segments(line);
  const cell = all[Math.min(column, all.length - 1)];
  if (cell === undefined) return { from: line.length, to: line.length };
  const text = line.slice(cell.from, cell.to);
  if (trim(text) === "") {
    const at = Math.min(cell.from + 1, cell.to);
    return { from: at, to: at };
  }
  const from = cell.from + (text.length - trimStart(text).length);
  return { from, to: from + trim(text).length };
}

/** The cell the offset of the line stands in; before the first one it is the first. */
export function columnAt(line: string, offset: number): number {
  const all = segments(line);
  let column = 0;
  for (let index = 1; index < all.length; index += 1) {
    if ((all[index]?.from ?? 0) <= offset) column = index;
  }
  return column;
}

function alignOf(cell: string): Align | null {
  if (!/^:?-+:?$/.test(cell)) return null;
  const left = cell.startsWith(":");
  const right = cell.endsWith(":");
  return left && right ? "center" : left ? "left" : right ? "right" : "none";
}

/** The table of these lines: header, delimiter row and body; `null` when they are none. */
export function parseTable(lines: readonly string[]): Table | null {
  const [header, delimiter, ...body] = lines;
  if (header === undefined || delimiter === undefined || !isRow(header)) return null;
  const aligns: Align[] = [];
  for (const cell of splitRow(delimiter)) {
    const align = alignOf(cell);
    if (align === null) return null;
    aligns.push(align);
  }
  const head = splitRow(header);
  if (aligns.length === 0 || head.length !== aligns.length) return null;
  return {
    indent: /^[ \t]*/.exec(header)?.[0] ?? "",
    aligns,
    rows: [head, ...body.map(splitRow)],
  };
}

const WIDE =
  /[\u1100-\u115F\u2E80-\u303E\u3041-\u33FF\u3400-\u4DBF\u4E00-\u9FFF\uA000-\uA4CF\uAC00-\uD7A3\uF900-\uFAFF\uFE30-\uFE4F\uFF00-\uFF60\uFFE0-\uFFE6]|[\u{1F300}-\u{1F64F}\u{1F900}-\u{1F9FF}\u{20000}-\u{3FFFD}]|\p{Emoji_Presentation}|\p{Extended_Pictographic}\uFE0F/u;
const NO_WIDTH = /^[\p{Mn}\p{Me}\p{Cf}]/u;
const graphemes = new Intl.Segmenter();

/** The columns `text` takes in a monospaced font: wide characters two, marks none. */
export function displayWidth(text: string): number {
  if (/^[ -~]*$/.test(text)) return text.length;
  let width = 0;
  for (const { segment } of graphemes.segment(text)) {
    if (WIDE.test(segment)) width += 2;
    else if (!NO_WIDTH.test(segment)) width += 1;
  }
  return width;
}

function delimiterCell(align: Align, width: number): string {
  if (align === "center") return `:${"-".repeat(width - 2)}:`;
  if (align === "left") return `:${"-".repeat(width - 1)}`;
  if (align === "right") return `${"-".repeat(width - 1)}:`;
  return "-".repeat(width);
}

/**
 * The table's lines with aligned columns. A row with fewer cells gets empty ones; cells beyond
 * the last column stay behind it, so nothing typed is lost.
 */
export function formatTable({ indent, aligns, rows }: Table): string[] {
  const widths = aligns.map((_align, column) =>
    Math.min(
      MAX_PAD,
      rows.reduce((most, row) => Math.max(most, displayWidth(row[column] ?? "")), MIN_WIDTH),
    ),
  );
  const line = (cells: readonly string[]) => `${indent}| ${cells.join(" | ")} |`;
  const row = (cells: readonly string[]) =>
    line([
      ...widths.map((width, column) => {
        const cell = cells[column] ?? "";
        return cell + " ".repeat(Math.max(0, width - displayWidth(cell)));
      }),
      ...cells.slice(widths.length),
    ]);
  const [header = [], ...body] = rows;
  const delimiter = line(aligns.map((align, column) => delimiterCell(align, widths[column] ?? 3)));
  return [row(header), delimiter, ...body.map(row)];
}

const blankRow = (columns: number): string[] => Array.from({ length: columns }, () => "");

export function emptyTable(columns: number, bodyRows: number): Table {
  return {
    indent: "",
    aligns: Array.from({ length: columns }, (): Align => "none"),
    rows: Array.from({ length: bodyRows + 1 }, () => blankRow(columns)),
  };
}

/** A new empty body row that becomes row `at` (1 is right below the header). */
export function insertRow(table: Table, at: number): Table {
  const rows = [...table.rows];
  rows.splice(Math.max(1, at), 0, blankRow(table.aligns.length));
  return { ...table, rows };
}

/** Without body row `at`; the header stays. */
export function deleteRow(table: Table, at: number): Table {
  return at < 1 ? table : { ...table, rows: table.rows.filter((_row, index) => index !== at) };
}

/** A new empty column that becomes column `at`. */
export function insertColumn(table: Table, at: number): Table {
  const aligns = [...table.aligns];
  aligns.splice(at, 0, "none");
  const rows = table.rows.map((row) => {
    const cells = [...row, ...blankRow(Math.max(0, at - row.length))];
    cells.splice(at, 0, "");
    return cells;
  });
  return { ...table, aligns, rows };
}

/** Without column `at`; the last one stays. */
export function deleteColumn(table: Table, at: number): Table {
  if (table.aligns.length < 2) return table;
  return {
    ...table,
    aligns: table.aligns.filter((_align, column) => column !== at),
    rows: table.rows.map((row) => row.filter((_cell, column) => column !== at)),
  };
}
