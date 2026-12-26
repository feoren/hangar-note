// Which lines of a Markdown text are headings of the note itself: not those in a code block, and not
// those in a list or a quote, which belong to that and start no section of the note. Follows the
// block rules of the preview (markdown-it, CommonMark) line by line, without building anything, so
// the outline, folding and the preview agree; headingScan.test.ts compares them on random texts.
//
// `lineShape` says what of a line these rules look at: a change that keeps the shapes of its lines
// keeps the headings, and the text need not be read again.

/** The mark of a list item, with what follows it. */
const ITEM = /^(?:[-*+]|(\d{1,9})[.)])(?=[ \t]|$)/;
const FENCE = /^(`{3,}|~{3,})(.*)$/;
const RULE = /^(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})$/;
const HEADING = /^#{1,6}(?=[ \t]|$)/;
const UNDERLINE = /^(?:=+|-+)[ \t]*$/;
/** "- |" would be the item of a list. */
const DELIMITERS = /^(?:[|:][-:| \t]|-[-:|])[-:| \t]*$/;

/** A line that starts like text: nothing here can be a mark, whatever comes behind it. */
const PLAIN_START = /^[^\s\d#>`~|:=_*+-]/;
const PREFIX = /^[ \t]*(?:(?:>|[-*+](?=[ \t])|\d{1,9}[.)](?=[ \t]))[ \t]*)*/;

/** What of the line decides the blocks of the text; the same shape, the same headings. */
export function lineShape(line: string): string {
  const prefix = PREFIX.exec(line)?.[0] ?? "";
  const rest = line.slice(prefix.length);
  if (PLAIN_START.test(rest)) return `${prefix}a${String(cells(rest))}`;
  return rest.startsWith("|") && !DELIMITERS.test(rest) ? `${prefix}|${String(cells(rest))}` : line;
}

/** Cells of a table's row, or 0 for a line that is none. */
function cells(line: string): number {
  const row = line.trim();
  if (!row.includes("|")) return 0;
  let bars = 0;
  for (let at = 0; at < row.length; at += 1) {
    if (row[at] === "\\") at += 1;
    else if (row[at] === "|") bars += 1;
  }
  const open = row.startsWith("|") ? 1 : 0;
  const closed = row.length > 1 && row.endsWith("|") && !row.endsWith("\\|") ? 1 : 0;
  return bars + 1 - open - closed;
}

/** Whether `line` below a line of `head` cells makes the two a table. */
function delimits(line: string, head: number): boolean {
  if (head === 0 || !DELIMITERS.test(line)) return false;
  const row = line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|");
  return row.length === head && row.every((cell) => /^:?-+:?$/.test(cell.trim()));
}

/** An item of a list: the kind of its mark, and the columns its text is indented by. */
interface Item {
  mark: string;
  width: number;
}
/** What a line can stand in; `null` is a quote. */
type Container = Item | null;

/** A place in a line, with the column where the text of the innermost container begins. */
interface Place {
  at: number;
  column: number;
  base: number;
}

/** The place behind the blanks at `at`; a tab reaches to the next fourth column. */
function skip(line: string, { at, column, base }: Place): Place {
  for (; at < line.length; at += 1) {
    if (line[at] === "\t") column += 4 - (column % 4);
    else if (line[at] === " ") column += 1;
    else break;
  }
  return { at, column, base };
}

/** Behind the mark of a quote and the one blank that belongs to it. */
function intoQuote(line: string, { at, column }: Place): Place {
  const blank = line[at + 1] === " " || line[at + 1] === "\t";
  return skip(line, { at: at + 1, column: column + 1, base: column + (blank ? 2 : 1) });
}

/** How many of the open containers a line goes on with, and the place behind their marks. */
function enter(line: string, open: readonly Container[]): Place & { kept: number } {
  let place = skip(line, { at: 0, column: 0, base: 0 });
  let kept = 0;
  for (const container of open) {
    if (container === null) {
      if (line[place.at] !== ">" || place.column < place.base) break;
      place = intoQuote(line, place);
    } else if (place.at < line.length) {
      if (place.column - place.base < container.width) break;
      place = { ...place, base: place.base + container.width };
    }
    kept += 1;
  }
  return { ...place, kept };
}

/** The kind of an item's mark: lists end where it changes. */
const kindOf = (item: RegExpExecArray) => item[0].slice(-1);

/** Whether `rest` begins something that ends a paragraph above it. */
function interrupts(rest: string): boolean {
  const fence = FENCE.exec(rest);
  if (fence !== null) return rest.startsWith("~") || !(fence[2] ?? "").includes("`");
  if (rest.startsWith(">") || RULE.test(rest) || HEADING.test(rest)) return true;
  const item = ITEM.exec(rest);
  return item !== null && rest.slice(item[0].length).trim() !== "" && Number(item[1] ?? 1) === 1;
}

/** The indexes of the lines that are headings of the note. */
export function headingLines(lines: Iterable<string>): number[] {
  const found: number[] = [];
  let open: readonly Container[] = [];
  let fence: { mark: string; length: number; depth: number } | null = null;
  /** What the next line may go on with: a paragraph, or the rows of a table. */
  let text = false;
  let table = false;
  /** An item with nothing behind its mark yet: a blank line ends it. */
  let bare = false;
  /** Where the last line could be the head of a table, which only the line below decides. */
  let heads: { open: readonly Container[]; cells: number; column: number }[] = [];
  let index = -1;

  for (const line of lines) {
    index += 1;
    // By far the most lines: text outside of everything.
    if (open.length === 0 && fence === null && PLAIN_START.test(line) && !line.includes("|")) {
      text = !table;
      bare = false;
      heads = [];
      continue;
    }

    if (heads.length > 0) {
      const head = heads.find((each) => {
        const { at, column, base, kept } = enter(line, each.open);
        return (
          kept === each.open.length &&
          column >= each.column &&
          column - base < 4 &&
          delimits(line.slice(at), each.cells)
        );
      });
      heads = [];
      if (head !== undefined) {
        // A table comes before all else: what the line above seemed to be, it is not.
        if (found.at(-1) === index - 1) found.pop();
        ({ open } = head);
        [fence, text, table, bare] = [null, false, true, false];
        continue;
      }
    }

    const { kept: goesOn, ...start } = enter(line, open);
    let [kept, place]: [number, Place] = [goesOn, start];

    if (place.at >= line.length) {
      if (bare && kept === open.length) kept -= 1;
      open = open.slice(0, kept);
      if (fence !== null && kept < fence.depth) fence = null;
      [text, table, bare] = [false, false, false];
      continue;
    }

    if (fence !== null) {
      if (kept >= fence.depth) {
        const closing = place.column - place.base < 4 ? FENCE.exec(line.slice(place.at)) : null;
        const [run, rest] = [closing?.[1] ?? "", closing?.[2] ?? ""];
        if (run[0] === fence.mark && run.length >= fence.length && rest.trim() === "") fence = null;
        continue;
      }
      fence = null;
    }

    /** Ends what this line does not go on with, before something new begins. */
    const close = () => {
      open = open.slice(0, kept);
      [text, table, bare] = [false, false, false];
    };
    const bars = line.includes("|");
    for (;;) {
      const rest = line.slice(place.at);
      const inside = kept === open.length;
      // Where the text above stands that this line may go on with, within items it is outside of.
      let column = place.base;
      for (const container of text ? open.slice(kept) : []) {
        if (container === null) break;
        column += container.width;
      }
      if (place.column - place.base >= 4) {
        // Text goes on however far it is indented; else this is code.
        if (!text || (!inside && place.column - column < 4 && interrupts(rest))) close();
        break;
      }
      const item = ITEM.exec(rest);
      // The next item of an open list is one, whatever it holds.
      const sibling = item !== null && open[kept]?.mark === kindOf(item);
      if (bars && !sibling) heads.push({ open: open.slice(0, kept), cells: cells(rest), column });

      const run = FENCE.exec(rest);
      if (run?.[1] !== undefined && (run[1].startsWith("~") || !(run[2] ?? "").includes("`"))) {
        close();
        fence = { mark: run[1].charAt(0), length: run[1].length, depth: open.length };
        break;
      }
      if (rest.startsWith(">")) {
        close();
        open = [...open, null];
        kept += 1;
        place = intoQuote(line, place);
        if (place.at >= line.length) break;
        continue;
      }
      if ((text && inside && UNDERLINE.test(rest)) || RULE.test(rest)) {
        close();
        break;
      }
      const empty = item !== null && rest.slice(item[0].length).trim() === "";
      // Within a text only an item that can begin a list ends it.
      if (item !== null && (!text || !inside || (!empty && Number(item[1] ?? 1) === 1))) {
        close();
        const behind = place.column + item[0].length;
        const next = skip(line, { at: place.at + item[0].length, column: behind, base: 0 });
        // From five blanks on, the text begins behind the first and is code.
        const base = empty || next.column - behind > 4 ? behind + 1 : next.column;
        open = [...open, { mark: kindOf(item), width: base - place.base }];
        kept += 1;
        place = { ...next, base };
        bare = empty;
        if (empty) break;
        continue;
      }
      if (HEADING.test(rest)) {
        close();
        if (open.length === 0) found.push(index);
        break;
      }
      if (table && inside) break;
      if (!text) close();
      text = true;
      break;
    }
  }
  return found;
}
