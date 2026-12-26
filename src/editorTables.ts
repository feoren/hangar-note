// Tables in the editor (ADR 0060): the keys inside a table, the small bar for its rows and
// columns, and the look of its lines. The text is the single source: every step reads the table
// anew and rewrites its lines in one change, so one undo takes one step back and a change from
// outside has nothing to clash with. The table itself is read and written by tables.ts.

import { completionStatus } from "@codemirror/autocomplete";
import { isolateHistory } from "@codemirror/commands";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  Prec,
  EditorState,
  type Extension,
  type Range,
  type RangeSet,
  type TransactionSpec,
} from "@codemirror/state";
import {
  BlockWrapper,
  Decoration,
  EditorView,
  keymap,
  ViewPlugin,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";

import { blockText } from "./blockInsert";
import { shownFrames } from "./editorFold";
import { createTranslator, detectLanguage } from "./i18n";
import { lineIcon, type IconShape } from "./lineIcon";
import { matchTableBarShortcut } from "./shortcuts";
import {
  bars,
  cellSpan,
  columnAt,
  deleteColumn,
  deleteRow,
  drawnCells,
  emptyTable,
  formatTable,
  insertColumn,
  insertRow,
  isRow,
  MAX_TABLE_CHARS,
  parseTable,
  type Align,
  type Table,
} from "./tables";

/** A table's size as it is inserted: columns, and rows below the header. */
const NEW_COLUMNS = 3;
const NEW_ROWS = 2;

/** How long a long note may be parsed on to find the table at the cursor. */
const PARSE_MS = 50;

/** The table the cursor stands in. */
export interface TableAt {
  from: number;
  to: number;
  lines: string[];
  table: Table;
  /** The line of the table: 0 the header, 1 the delimiter row. */
  line: number;
  /** The row of `table.rows`, -1 on the delimiter row. */
  row: number;
  column: number;
}

/** Whether the line at `pos` belongs to a table of the note itself, not of a quote or a list. */
function tableNode(state: EditorState, pos: number): { from: number; to: number } | null {
  const line = state.doc.lineAt(pos);
  const start = line.from + (line.text.length - line.text.trimStart().length);
  const tree = ensureSyntaxTree(state, line.to, PARSE_MS) ?? syntaxTree(state);
  let node: ReturnType<typeof tree.resolveInner> | null = tree.resolveInner(start, 1);
  for (; node !== null; node = node.parent) {
    if (node.name === "Table" && node.parent?.name === "Document") {
      return { from: node.from, to: node.to };
    }
  }
  return null;
}

/** The rows of the table `pos` lies in: where they begin and end, and how columns are set. */
export function tableRows(
  state: EditorState,
  pos: number,
): { from: number; to: number; aligns: readonly Align[] } | null {
  const node = tableNode(state, pos);
  if (node === null) return null;
  const first = state.doc.lineAt(node.from);
  let end = state.doc.lineAt(node.to);
  while (end.number > first.number && !isRow(end.text)) end = state.doc.line(end.number - 1);
  if (end.number === first.number) return null;
  const second = state.doc.line(first.number + 1);
  return {
    from: first.from,
    to: end.to,
    aligns: parseTable([first.text, second.text])?.aligns ?? [],
  };
}

/** A row that is not in the text (yet), drawn so that it shares the columns of those around it. */
export function drawnRow(doc: Document, line: string, aligns: readonly Align[]): HTMLElement {
  const row = doc.createElement("div");
  row.className = "cm-ai-row";
  for (const [column, { content }] of drawnCells(line).entries()) {
    const align = aligns[column] ?? "none";
    const cell = doc.createElement("span");
    cell.className = `cm-table-cell${align === "center" || align === "right" ? ` cm-table-${align}` : ""}`;
    cell.textContent = line.slice(content.from, content.to).replace(/\\\|/g, "|");
    row.append(cell);
  }
  // The unseen opening bar of the other rows, so the text of the first column lines up.
  if (/^[ \t]*\|/.test(line)) {
    const bar = doc.createElement("span");
    bar.className = "cm-table-pipe";
    bar.setAttribute("aria-hidden", "true");
    bar.textContent = "|";
    row.firstElementChild?.prepend(bar);
  }
  return row;
}

/** The table at the selection, which has to lie within one of its rows; `null` without one. */
export function tableAt(state: EditorState): TableAt | null {
  const { main, ranges } = state.selection;
  const current = state.doc.lineAt(main.head);
  if (ranges.length > 1 || main.from < current.from || main.to > current.to) return null;
  if (!isRow(current.text)) return null;
  const node = tableNode(state, main.head);
  if (node === null || node.to - node.from > MAX_TABLE_CHARS) return null;
  const first = state.doc.lineAt(node.from);
  const lines: string[] = [];
  let to = first.from;
  for (let number = first.number; number <= state.doc.lines; number += 1) {
    const line = state.doc.line(number);
    if (line.from > node.to || !isRow(line.text)) break;
    lines.push(line.text);
    to = line.to;
  }
  const line = current.number - first.number;
  const table = parseTable(lines);
  if (table === null || line < 0 || line >= lines.length) return null;
  const column = Math.min(
    columnAt(current.text, main.head - current.from),
    table.aligns.length - 1,
  );
  const row = line === 1 ? -1 : line === 0 ? 0 : line - 1;
  return { from: first.from, to, lines, table, line, row, column };
}

const lineOfRow = (row: number) => (row === 0 ? 0 : row + 1);

/** Rewrites the table and puts the cursor behind the content of a cell, in one step. */
function write(view: EditorView, at: TableAt, table: Table, row: number, column: number): void {
  const lines = formatTable(table);
  const target = lineOfRow(row);
  const before = lines.slice(0, target).reduce((sum, line) => sum + line.length + 1, 0);
  const cursor = at.from + before + cellSpan(lines[target] ?? "", column).to;
  const insert = lines.join("\n");
  const changed = insert !== at.lines.join("\n");
  view.dispatch({
    ...(changed
      ? {
          changes: { from: at.from, to: at.to, insert },
          annotations: isolateHistory.of("full"),
          userEvent: "input.table",
        }
      : { userEvent: "select.table" }),
    selection: EditorSelection.cursor(cursor),
    scrollIntoView: true,
  });
}

/**
 * Tab and Shift+Tab: to the next cell or the one before; Tab in the last one adds a row. `false`
 * outside a table and for Shift+Tab in the first cell, so the key does what it always did.
 */
export function tableTab(step: 1 | -1) {
  return (view: EditorView): boolean => {
    if (view.state.readOnly) return false;
    const at = tableAt(view.state);
    if (at === null) return false;
    const last = at.table.aligns.length - 1;
    let row = at.row;
    let column = at.column + step;
    if (row === -1) {
      row = step === 1 ? 1 : 0;
      column = step === 1 ? 0 : last;
    } else if (column > last) {
      row += 1;
      column = 0;
    } else if (column < 0) {
      if (row === 0) return false;
      row -= 1;
      column = last;
    }
    const table = row < at.table.rows.length ? at.table : insertRow(at.table, row);
    write(view, at, table, row, column);
    return true;
  };
}

/** Removes the empty last row and goes on below the table, after a blank line. */
function leaveTable(view: EditorView, at: TableAt): void {
  const insert = `${formatTable(deleteRow(at.table, at.row)).join("\n")}\n\n`;
  const next = at.to < view.state.doc.length ? view.state.doc.lineAt(at.to + 1).text : null;
  view.dispatch({
    // A line of text right below keeps its distance from the new one.
    changes: {
      from: at.from,
      to: at.to,
      insert: next === null || next === "" ? insert : `${insert}\n`,
    },
    selection: EditorSelection.cursor(at.from + insert.length),
    annotations: isolateHistory.of("full"),
    userEvent: "input.table",
    scrollIntoView: true,
  });
}

/**
 * Enter goes to the cell below and adds a row under the last one; on an empty last row it leaves
 * the table. Before the first bar, and behind the last bar of the last line, it is the usual new
 * line.
 */
export function tableEnter(view: EditorView): boolean {
  if (view.state.readOnly) return false;
  const at = tableAt(view.state);
  if (at === null) return false;
  const line = view.state.doc.lineAt(view.state.selection.main.head);
  const offset = view.state.selection.main.head - line.from;
  const text = line.text.trimEnd();
  if (offset <= line.text.length - line.text.trimStart().length) return false;
  const isLast = at.line === at.lines.length - 1;
  if (isLast && at.row > 0 && at.table.rows[at.row]?.every((cell) => cell === "") === true) {
    leaveTable(view, at);
    return true;
  }
  if (isLast && offset >= text.length && text.endsWith("|")) return false;
  const row = at.row === -1 ? 1 : at.row + 1;
  const table = row < at.table.rows.length ? at.table : insertRow(at.table, row);
  write(view, at, table, row, at.column);
  return true;
}

export type TableAction = "rowAdd" | "rowDelete" | "columnAdd" | "columnDelete";

const ACTIONS: readonly TableAction[] = ["rowAdd", "rowDelete", "columnAdd", "columnDelete"];

/** Whether the bar's button can do something where the cursor stands. */
export function tableCan(at: TableAt, action: TableAction): boolean {
  if (action === "rowDelete") return at.row > 0;
  if (action === "columnDelete") return at.table.aligns.length > 1;
  return true;
}

export function tableAction(view: EditorView, action: TableAction): void {
  if (view.state.readOnly) return;
  const at = tableAt(view.state);
  if (at === null || !tableCan(at, action)) return;
  const { table, column } = at;
  const row = Math.max(0, at.row);
  if (action === "rowAdd") {
    write(view, at, insertRow(table, row + 1), row + 1, column);
  } else if (action === "rowDelete") {
    const next = deleteRow(table, row);
    write(view, at, next, Math.min(row, next.rows.length - 1), column);
  } else if (action === "columnAdd") {
    write(view, at, insertColumn(table, column + 1), row, column + 1);
  } else {
    const next = deleteColumn(table, column);
    write(view, at, next, row, Math.min(column, next.aligns.length - 1));
  }
}

/**
 * A new table in place of the line `from` to `to` lie on, without that stretch (the typed "/"), or
 * below a line with text; the cursor lands in the first header cell.
 */
export function tableInsertion(state: EditorState, from: number, to: number): TransactionSpec {
  const line = state.doc.lineAt(to);
  const kept =
    from >= line.from
      ? line.text.slice(0, from - line.from) + line.text.slice(to - line.from)
      : line.text;
  const lines = formatTable(emptyTable(NEW_COLUMNS, NEW_ROWS));
  const { insert, at } = blockText(
    {
      line: kept,
      above: line.number > 1 ? state.doc.line(line.number - 1).text : null,
      below: line.number < state.doc.lines ? state.doc.line(line.number + 1).text : null,
    },
    lines.join("\n"),
  );
  return {
    changes: { from: line.from, to: line.to, insert },
    selection: EditorSelection.cursor(line.from + at + cellSpan(lines[0] ?? "", 0).to),
    annotations: isolateHistory.of("full"),
    userEvent: "input.table.insert",
    scrollIntoView: true,
  };
}

// ---- Several lines into a cell -----------------------------------------------------------------

/**
 * Whether text put at `from` to `to` lands in a cell: on one line of a table, between bars. At the
 * very start of a row and behind its closing bar new lines add rows, as typed.
 */
function inCell(state: EditorState, from: number, to: number): boolean {
  const line = state.doc.lineAt(from);
  if (to > line.to || !isRow(line.text) || tableNode(state, from) === null) return false;
  const offset = from - line.from;
  if (/^[ \t]*$/.test(line.text.slice(0, offset))) return false;
  const last = bars(line.text).at(-1) ?? line.text.length;
  return !(offset > last && /^[ \t]*$/.test(line.text.slice(last + 1)));
}

/** Text that begins and ends with a bar is rows of a table, meant as such. */
function isRows(text: string): boolean {
  const trimmed = text.trim();
  return (
    trimmed.length > 1 && trimmed.startsWith("|") && bars(trimmed).at(-1) === trimmed.length - 1
  );
}

/**
 * A cell is one line of text: what is pasted, dropped or dictated into one has its breaks as
 * blanks and its bars as `\|`, unless it is rows itself. Typed bars split as ever.
 */
const oneLineCells = EditorState.transactionFilter.of((transaction) => {
  const put = ["input.paste", "input.drop", "input.dictation", "input.complete.snippet"];
  if (!put.some((event) => transaction.isUserEvent(event))) return transaction;
  const changes: { from: number; to: number; insert: string }[] = [];
  transaction.changes.iterChanges((fromA, toA, fromB, _toB, inserted) => {
    const text = inserted.toString();
    if (!inCell(transaction.startState, fromA, toA) || isRows(text)) return;
    // The character in front counts: a backslash there already keeps the bar as text.
    const before = transaction.newDoc.sliceString(Math.max(0, fromB - 1), fromB);
    for (const found of text.matchAll(/\n+|\|/g)) {
      const from = fromB + found.index;
      if (found[0] !== "|") changes.push({ from, to: from + found[0].length, insert: " " });
      else if ((text[found.index - 1] ?? before) !== "\\")
        changes.push({ from, to: from, insert: "\\" });
    }
  });
  return changes.length === 0 ? transaction : [transaction, { changes, sequential: true }];
});

// ---- Look --------------------------------------------------------------------------------------

// Drawn as a table without replacing anything: each line is a table row and each stretch between
// two bars a table cell, so the browser lines the columns up whatever the font, wide characters or
// the alignment of the source. The bars stay in the text, unseen; the cells' borders stand in
// their places. Padding blanks take no room unless the cursor is in them. The delimiter row is
// folded to the line under the header and unfolds while the cursor stands in it.

interface Drawn {
  decorations: DecorationSet;
  /** The cells, outside every other mark, so none of them cuts a cell in two. */
  cells: DecorationSet;
  wrappers: RangeSet<BlockWrapper>;
}

const wrapper = BlockWrapper.create({ tagName: "div", attributes: { class: "cm-table-block" } });
const pipe = Decoration.mark({ class: "cm-table-pipe" });
const pad = Decoration.mark({ class: "cm-table-pad" });
/** A word that keeps its bar beside it: a narrow column would else put the bar on its own line. */
const whole = Decoration.mark({ class: "cm-table-whole" });
/** A longer word has to be able to break. */
const MAX_WHOLE = 24;

const lineClass = (name: string) => Decoration.line({ class: `cm-table-line ${name}`.trim() });
const headLine = lineClass("cm-table-head");
const bodyLine = lineClass("");
const openDelimiter = lineClass("cm-table-delimiter");
const foldedDelimiter = lineClass("cm-table-delimiter cm-table-folded");

const cellMarks: Readonly<Record<Align, Decoration>> = {
  none: Decoration.mark({ class: "cm-table-cell" }),
  left: Decoration.mark({ class: "cm-table-cell" }),
  center: Decoration.mark({ class: "cm-table-cell cm-table-center" }),
  right: Decoration.mark({ class: "cm-table-cell cm-table-right" }),
};

/**
 * Where something set at the start of the line stands inside its first cell: before it, the
 * element would be a column of its own. Behind the opening bar; without one behind the first text.
 * A line that is no row keeps its start.
 */
export function inFirstCell(line: string): number {
  if (!isRow(line)) return 0;
  const opening = /^[ \t]*\|/.exec(line)?.[0].length;
  return opening ?? cellSpan(line, 0).to;
}

/** The marks of one row: its cells, the bars and the blanks that only pad the source. */
function drawRow(
  line: { from: number; text: string },
  aligns: readonly Align[],
  head: number | null,
  marks: Range<Decoration>[],
  cells: Range<Decoration>[],
): void {
  const splits = bars(line.text);
  for (const at of splits) marks.push(pipe.range(line.from + at, line.from + at + 1));
  for (const [column, cell] of drawnCells(line.text).entries()) {
    if (cell.from === cell.to) continue;
    cells.push(
      cellMarks[aligns[column] ?? "none"].range(line.from + cell.from, line.from + cell.to),
    );
    const bar = column === 0 ? line.text.indexOf("|") : -1;
    const open = bar >= 0 && bar < cell.content.from ? bar + 1 : cell.from;
    const close = splits.includes(cell.to - 1) && cell.to - 1 >= open ? cell.to - 1 : cell.to;
    const { from, to } = cell.content;
    const inside = (start: number, end: number) =>
      head !== null && head > line.from + start && head < line.from + end;
    const hide = (start: number, end: number) => {
      marks.push(pad.range(line.from + start, line.from + end));
    };
    // In front, a blank stays only where the cursor of an empty cell stands.
    const lead = from < to ? open : open + 1;
    if (lead < from && !inside(lead, from)) hide(lead, from);
    // Behind, the blanks show while the cursor types in them.
    if (to < close && !(inside(to, close) || head === line.from + close)) hide(to, close);
    // A backslash that only keeps a bar from closing the cell.
    for (const escape of line.text.slice(from, to).matchAll(/\\\|/g)) {
      const at = from + escape.index;
      if (head === null || head < line.from + at || head > line.from + at + 2) hide(at, at + 1);
    }
    if (from === to) continue;
    const content = line.text.slice(from, to);
    const first = from + (content.split(" ", 1)[0] ?? "").length;
    const last = from + content.lastIndexOf(" ") + 1;
    const keep = (start: number, end: number, word: number) => {
      if (word <= MAX_WHOLE && start < end) {
        marks.push(whole.range(line.from + start, line.from + end));
      }
    };
    if (first === to) keep(open > cell.from ? cell.from : from, cell.to, to - from);
    else {
      if (open > cell.from) keep(cell.from, first, first - from);
      keep(last, cell.to, to - last);
    }
  }
}

/** Draws the rows in view of every table of the note. */
function drawTables(view: EditorView): Drawn {
  const { doc, selection } = view.state;
  const head = view.hasFocus && !view.state.readOnly ? selection.main.head : null;
  const marks: Range<Decoration>[] = [];
  const cells: Range<Decoration>[] = [];
  const wrappers: Range<BlockWrapper>[] = [];
  let last = -1;
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(view.state).iterate({
      from,
      to,
      enter: (node) => {
        if (node.name !== "Table") return;
        if (node.node.parent?.name !== "Document" || node.from <= last) return false;
        last = node.from;
        const first = doc.lineAt(node.from);
        let end = doc.lineAt(node.to);
        // Only the rows: a line without a bar at the end of the node is not one.
        while (end.number > first.number && !isRow(end.text)) end = doc.line(end.number - 1);
        if (end.number === first.number) return false;
        const second = doc.line(first.number + 1);
        const aligns = parseTable([first.text, second.text])?.aligns ?? [];
        wrappers.push(wrapper.range(first.from, end.to));
        const top = Math.max(first.number, doc.lineAt(from).number);
        const bottom = Math.min(end.number, doc.lineAt(to).number);
        for (let number = top; number <= bottom; number += 1) {
          const line = doc.line(number);
          const delimiter = number === second.number;
          const open = head !== null && head >= line.from && head <= line.to;
          const look = delimiter
            ? open
              ? openDelimiter
              : foldedDelimiter
            : number === first.number
              ? headLine
              : bodyLine;
          marks.push(look.range(line.from));
          drawRow(line, delimiter ? [] : aligns, head, marks, cells);
        }
        return false;
      },
    });
  }
  return {
    decorations: Decoration.set(marks, true),
    cells: Decoration.set(cells, true),
    wrappers: BlockWrapper.set(wrappers, true),
  };
}

const drawing = ViewPlugin.fromClass(
  class {
    drawn: Drawn;
    constructor(view: EditorView) {
      this.drawn = drawTables(view);
    }
    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        update.selectionSet ||
        update.focusChanged ||
        update.startState.readOnly !== update.state.readOnly ||
        syntaxTree(update.startState) !== syntaxTree(update.state)
      ) {
        this.drawn = drawTables(update.view);
      }
    }
  },
  {
    decorations: (value) => value.drawn.decorations,
    provide: (self) => [
      EditorView.outerDecorations.of((view) => view.plugin(self)?.drawn.cells ?? Decoration.none),
      EditorView.blockWrappers.of((view) =>
        shownFrames(view, view.plugin(self)?.drawn.wrappers ?? BlockWrapper.set([])),
      ),
    ],
  },
);

const rule = "1px solid color-mix(in srgb, var(--note-text) 24%, transparent)";

const theme = EditorView.theme({
  // The rows inside make one table of their own, as wide as they need.
  // Space above and below only as padding: CodeMirror does not count margins (editorMargins.test.ts).
  ".cm-table-block": {
    margin: "0",
    padding: "4px 0",
    borderCollapse: "collapse",
    overflowX: "auto",
  },
  ".cm-table-line, .cm-ai-row": { display: "table-row" },
  ".cm-ai-row": { background: "color-mix(in srgb, var(--note-accent) 16%, transparent)" },
  ".cm-table-cell": {
    display: "table-cell",
    padding: "3px 4px 3px 8px",
    border: rule,
    verticalAlign: "top",
    // A word is broken only where it alone is wider than the window.
    whiteSpace: "pre-wrap",
    overflowWrap: "break-word",
  },
  ".cm-table-head .cm-table-cell": {
    fontWeight: "700",
    borderBottomWidth: "2px",
    backgroundColor: "color-mix(in srgb, var(--note-text) 6%, transparent)",
  },
  ".cm-table-center": { textAlign: "center" },
  ".cm-table-right": { textAlign: "right" },
  // Also the span inside that the highlighter colors.
  ".cm-table-pipe, .cm-table-pipe *": { color: "transparent !important" },
  // No width, but the full height: a smaller font would shift the boxes the cursor is found by.
  ".cm-table-pad": {
    display: "inline-block",
    width: "0",
    overflow: "hidden",
    whiteSpace: "pre",
    verticalAlign: "top",
  },
  ".cm-table-whole": { whiteSpace: "nowrap" },
  ".cm-table-delimiter .cm-table-cell": { color: "var(--note-muted)" },
  ".cm-table-folded .cm-table-cell": {
    paddingTop: "0",
    paddingBottom: "0",
    fontSize: "0",
    lineHeight: "0",
  },
});

/**
 * A click in a cell leaves the cursor in that cell. Right of a short text the nearest place lies
 * behind the closing bar, and in front of a row's opening bar typing would make a new column.
 */
function keepInCell(event: MouseEvent, view: EditorView): boolean {
  const cell = event.target instanceof Element ? event.target.closest(".cm-table-cell") : null;
  const row = cell?.closest(".cm-table-line");
  const { main } = view.state.selection;
  if (!cell || !row || !main.empty) return false;
  const line = view.state.doc.lineAt(view.posAtDOM(row));
  const column = [...row.querySelectorAll(".cm-table-cell")].indexOf(cell);
  const bounds = drawnCells(line.text)[column];
  if (bounds === undefined) return false;
  const first = column === 0 ? line.text.indexOf("|") : -1;
  const from = first >= 0 && first < bounds.content.from ? first + 1 : bounds.from;
  const closed = bars(line.text).includes(bounds.to - 1);
  const at = line.from + from;
  const end = line.from + bounds.to - (closed ? 1 : 0);
  const head = Math.min(Math.max(main.head, at), Math.max(at, end));
  if (head !== main.head) {
    view.dispatch({ selection: { anchor: head }, userEvent: "select.pointer" });
  }
  return false;
}

// ---- Up and down past the folded row -----------------------------------------------------------

/**
 * The arrow keys go between the header and the first row as if the delimiter row were not there:
 * into the same cell, as far into it as they were.
 */
function stepOverDelimiter(forward: boolean, extend: boolean) {
  return (view: EditorView): boolean => {
    const { state } = view;
    const range = state.selection.main;
    const line = state.doc.lineAt(range.head);
    const between = line.number + (forward ? 1 : -1);
    const target = line.number + (forward ? 2 : -2);
    if (between < 1 || between > state.doc.lines || target < 1 || target > state.doc.lines) {
      return false;
    }
    const delimiter = state.doc.line(between);
    const node = tableNode(state, delimiter.from);
    if (node === null || state.doc.lineAt(node.from).number + 1 !== between) return false;
    // Still inside a cell that wraps: the usual step.
    const moved = view.moveVertically(range, forward);
    if (moved.head !== range.head && moved.head >= line.from && moved.head <= line.to) return false;
    const to = state.doc.line(target);
    const offset = range.head - line.from;
    const column = columnAt(line.text, offset);
    const into = Math.max(0, offset - cellSpan(line.text, column).from);
    const cell = cellSpan(to.text, column);
    const head = to.from + Math.min(cell.to, cell.from + into);
    view.dispatch({
      selection: EditorSelection.single(extend ? range.anchor : head, head),
      scrollIntoView: true,
      userEvent: "select",
    });
    return true;
  };
}

// ---- The bar of rows and columns ---------------------------------------------------------------

// A grid of two by two with a plus or a cross where the row or the column goes.
const ICONS: Readonly<Record<TableAction, readonly IconShape[]>> = {
  rowAdd: [["path", { d: "M2 2.5h12v5H2zM8 9.5v5M5.5 12h5" }]],
  rowDelete: [["path", { d: "M2 2.5h12v5H2zM6 10l4 4M10 10l-4 4" }]],
  columnAdd: [["path", { d: "M2.5 2h5v12h-5zM9.5 8h5M12 5.5v5" }]],
  columnDelete: [["path", { d: "M2.5 2h5v12h-5zM10 6l4 4M14 6l-4 4" }]],
};

const GAP = 4;
const EDGE = 4;

class TableBar {
  private readonly dom: HTMLElement;
  private readonly buttons: HTMLButtonElement[] = [];
  private shown = false;

  constructor(private readonly view: EditorView) {
    const doc = view.dom.ownerDocument;
    const t = createTranslator(detectLanguage(doc.documentElement.lang));
    this.dom = doc.createElement("div");
    this.dom.className = "cm-table-bar";
    this.dom.setAttribute("role", "toolbar");
    this.dom.setAttribute("aria-label", t("table.bar"));
    this.dom.hidden = true;
    // The focus and the cursor stay in the text on a click.
    this.dom.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    for (const action of ACTIONS) {
      const button = doc.createElement("button");
      button.type = "button";
      button.dataset.action = action;
      const name = t(`table.${action}`);
      button.title = name;
      button.setAttribute("aria-label", name);
      button.append(lineIcon(ICONS[action], 16));
      button.addEventListener("click", () => {
        view.focus();
        tableAction(view, action);
      });
      this.buttons.push(button);
      this.dom.append(button);
    }
    this.dom.addEventListener("keydown", (event) => {
      this.key(event);
    });
    this.dom.addEventListener("focusout", (event) => {
      const next = event.relatedTarget;
      if (!(next instanceof Node) || !view.dom.contains(next)) this.hide();
    });
    view.dom.append(this.dom);
    view.scrollDOM.addEventListener("scroll", this.follow, { passive: true });
    doc.addEventListener("scroll", this.follow, { passive: true, capture: true });
    doc.defaultView?.addEventListener("resize", this.follow);
  }

  /** Whether the keyboard is on one of the buttons. */
  private focused(): boolean {
    return this.dom.contains(this.view.dom.ownerDocument.activeElement);
  }

  update(update: ViewUpdate) {
    if (
      update.docChanged ||
      update.selectionSet ||
      update.focusChanged ||
      update.geometryChanged ||
      update.transactions.length > 0
    ) {
      this.refresh();
    }
  }

  private refresh() {
    const { view } = this;
    const { state } = view;
    const wanted =
      (view.hasFocus || this.focused()) &&
      !state.readOnly &&
      !view.composing &&
      state.selection.main.empty &&
      completionStatus(state) === null;
    const at = wanted ? tableAt(state) : null;
    if (at === null) {
      this.hide();
      return;
    }
    this.shown = true;
    for (const [index, button] of this.buttons.entries()) {
      button.disabled = !tableCan(at, ACTIONS[index] ?? "rowAdd");
    }
    if (!this.focused()) this.rove(this.buttons[0]);
    this.place(at.from, at.to);
  }

  /** One stop for Tab; the arrows move within. */
  private rove(to: HTMLButtonElement | undefined) {
    for (const button of this.buttons) button.tabIndex = button === to ? 0 : -1;
  }

  /** Below the table, where a blank line usually is; above it without room there. */
  private place(from: number, to: number) {
    const { view, dom } = this;
    view.requestMeasure({
      key: this,
      read: () => {
        const row = (pos: number) => {
          const { node } = view.domAtPos(pos);
          const element = node instanceof Element ? node : node.parentElement;
          return element?.closest(".cm-table-line")?.getBoundingClientRect();
        };
        // The rows' own boxes: a cell beside the cursor's may wrap further down, and the box
        // around the table is as wide as the text.
        // A change from outside may have shortened the note since this was asked for.
        const start = Math.min(from, view.state.doc.length);
        const first = row(start);
        const last = row(Math.min(to, view.state.doc.length));
        return {
          top: first?.top ?? view.coordsAtPos(start, 1)?.top,
          bottom: last?.bottom,
          edge: first?.right,
          text: view.scrollDOM.getBoundingClientRect(),
        };
      },
      write: ({ top, bottom, edge, text }) => {
        if (!this.shown) return;
        dom.hidden = false;
        const { offsetWidth: width, offsetHeight: height } = dom;
        const window = dom.ownerDocument.documentElement;
        const floor = Math.min(text.bottom, window.clientHeight) - EDGE - height;
        const below = (bottom ?? floor) + GAP;
        const above = (top ?? text.top) - GAP - height;
        const y = below <= floor ? below : above >= Math.max(EDGE, text.top) ? above : floor;
        const right = Math.min(edge ?? text.right, text.right, window.clientWidth - EDGE);
        const x = Math.max(EDGE, right - width);
        // "fixed" may count from a box around the editor, so from the bar's own zero.
        dom.style.left = "0";
        dom.style.top = "0";
        const zero = dom.getBoundingClientRect();
        dom.style.left = `${String(Math.round(x - zero.left))}px`;
        dom.style.top = `${String(Math.round(y - zero.top))}px`;
      },
    });
  }

  private readonly follow = () => {
    if (this.shown) this.refresh();
  };

  private hide() {
    this.shown = false;
    this.dom.hidden = true;
  }

  /** Puts the keyboard on the first button; `false` when no bar shows. */
  enter(): boolean {
    if (!this.shown) return false;
    this.dom.hidden = false;
    const first = this.buttons.find((button) => !button.disabled);
    this.rove(first);
    first?.focus();
    return first !== undefined;
  }

  /** Back from the buttons into the text; `false` when the keyboard was not on them. */
  leave(): boolean {
    if (!this.focused()) return false;
    this.view.focus();
    return true;
  }

  private key(event: KeyboardEvent) {
    const usable = this.buttons.filter((button) => !button.disabled);
    const at = usable.findIndex((button) => button === event.target);
    const moves: Readonly<Record<string, number>> = {
      ArrowLeft: at - 1,
      ArrowRight: at + 1,
      Home: 0,
      End: usable.length - 1,
    };
    const next = moves[event.key];
    if (event.key === "Escape") this.view.focus();
    else if (next !== undefined && usable.length > 0) {
      const button = usable[(next + usable.length) % usable.length];
      this.rove(button);
      button?.focus();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }

  destroy() {
    this.hide();
    const doc = this.view.dom.ownerDocument;
    this.view.scrollDOM.removeEventListener("scroll", this.follow);
    doc.removeEventListener("scroll", this.follow, { capture: true });
    doc.defaultView?.removeEventListener("resize", this.follow);
    this.dom.remove();
  }
}

const barPlugin = ViewPlugin.define((view) => new TableBar(view), {
  eventHandlers: {
    keydown(event) {
      if (!matchTableBarShortcut(event) || !this.enter()) return false;
      event.preventDefault();
      return true;
    },
  },
});

/** Escape on a button of the table's bar: back into the text. */
export function leaveTableBar(view: EditorView): boolean {
  return view.plugin(barPlugin)?.leave() ?? false;
}

/** Comes before the Markdown keys, or their Enter would take the one of the table. */
export function tables(): Extension {
  const vertical = (key: string, forward: boolean) => ({
    key,
    run: stepOverDelimiter(forward, false),
    shift: stepOverDelimiter(forward, true),
  });
  return [
    Prec.high(
      keymap.of([
        { key: "Enter", run: tableEnter },
        vertical("ArrowDown", true),
        vertical("ArrowUp", false),
      ]),
    ),
    oneLineCells,
    EditorView.domEventHandlers({ click: keepInCell }),
    drawing,
    barPlugin,
    theme,
  ];
}
