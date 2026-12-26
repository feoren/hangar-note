// The formatting commands of the editor and what of it the selection already has (ADR 0040), for
// the shortcuts, the format bar over a selection and the fixed one of a sticky note alike. Each
// command is a toggle, and `activeFormats` answers by the same rule the toggle goes by, so a
// button that looks pressed always takes its format away.
//
// The marks of a line are hidden while it is not edited, so a selection seldom fits them exactly:
// inside a bold word the whole word loses its bold, a selection over a bold word becomes bold
// once, and one over several lines gets its marks line by line, since Markdown ends them there.
// Marks never land inside code, a link, an address or half of another format: a selection that
// cuts one in two stands for the whole of it.

import { ensureSyntaxTree, syntaxTree, syntaxTreeAvailable } from "@codemirror/language";
import {
  EditorSelection,
  type ChangeSpec,
  type EditorState,
  type TransactionSpec,
} from "@codemirror/state";

import type { InsertableCallout } from "./callouts";
import { calloutInsertion, calloutsIn } from "./editorCallouts";
import type { Span } from "./editorMarks";
import { tableAt, tableInsertion } from "./editorTables";
import { lineLinks, linkable } from "./links";
import { hasLinePrefix, textStart, toggleLinePrefix, toggleWrap, type LineKind } from "./noteText";

export type Format =
  "bold" | "italic" | "strike" | "heading" | "bullet" | "task" | "table" | "link";

/** What the command search can also do to the text: the bar over a selection has no box. */
export type TextCommand = Format | InsertableCallout;

type Inline = "bold" | "italic" | "strike";

const INLINE: Readonly<Record<Inline, { mark: string; node: string }>> = {
  bold: { mark: "**", node: "StrongEmphasis" },
  italic: { mark: "*", node: "Emphasis" },
  strike: { mark: "~~", node: "Strikethrough" },
};

const INLINE_NODES: ReadonlySet<string> = new Set(Object.values(INLINE).map(({ node }) => node));

/** Marks inside one of these would become part of it and break it. */
const WHOLE_NODES: ReadonlySet<string> = new Set([
  "Autolink",
  "Entity",
  "Escape",
  "HTMLTag",
  "Image",
  "InlineCode",
  "Link",
  "URL",
]);

type TreeNode = ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]>;

/** A selection is a short way into the text; a long note is parsed up to it if need be. */
const PARSE_MS = 100;

function treeAt(state: EditorState, upto: number) {
  return ensureSyntaxTree(state, upto, PARSE_MS) ?? syntaxTree(state);
}

/** Whether any part of the selection lies in a block of code. */
export function inCodeBlock(state: EditorState): boolean {
  const { from, to } = state.selection.main;
  let found = false;
  treeAt(state, to).iterate({
    from,
    to,
    enter: (node) => {
      if (node.name === "FencedCode" || node.name === "CodeBlock") found = true;
      return !found;
    },
  });
  return found;
}

/** The text of the link to a note around `span`, brackets left out; `null` without one. */
function linkAround(state: EditorState, span: Span): Span | null {
  const line = state.doc.lineAt(span.from);
  for (const link of lineLinks(line.text)) {
    const from = line.from + link.from;
    const to = line.from + link.to;
    if (span.from >= from - 2 && span.to <= to + 2) return { from, to };
  }
  return null;
}

const holds = (outer: Span, inner: Span) => outer.from <= inner.from && outer.to >= inner.to;

/** The inline parts of the text: formats, and what no mark may go into (code, links, images). */
interface Parts {
  formats: TreeNode[];
  wholes: Span[];
}

/** The parts of each line from `from` to `to` by its number; one over several lines is in each. */
interface PartsIndex extends Span {
  lines: Map<number, Parts>;
}

/** Built once for the selection: a long one asks for the parts of each of its lines many times. */
const indexes = new WeakMap<EditorState, PartsIndex>();

function indexParts(state: EditorState, span: Span): PartsIndex {
  const from = state.doc.lineAt(span.from).from;
  const to = state.doc.lineAt(span.to).to;
  const lines = new Map<number, Parts>();
  const add = (part: Span, put: (parts: Parts) => void) => {
    const last = state.doc.lineAt(Math.min(part.to, to)).number;
    for (let n = state.doc.lineAt(Math.max(part.from, from)).number; n <= last; n++) {
      let parts = lines.get(n);
      if (parts === undefined) lines.set(n, (parts = { formats: [], wholes: [] }));
      put(parts);
    }
  };
  treeAt(state, to).iterate({
    from,
    to,
    enter: (node) => {
      if (INLINE_NODES.has(node.name)) {
        const format = node.node;
        add(format, ({ formats }) => formats.push(format));
      } else if (WHOLE_NODES.has(node.name)) {
        const whole = { from: node.from, to: node.to };
        add(whole, ({ wholes }) => wholes.push(whole));
      }
    },
  });
  for (let pos = from; pos <= to;) {
    const line = state.doc.lineAt(pos);
    for (const link of lineLinks(line.text)) {
      const whole = { from: line.from + link.from - 2, to: line.from + link.to + 2 };
      add(whole, ({ wholes }) => wholes.push(whole));
    }
    pos = line.to + 1;
  }
  return { from, to, lines };
}

/** The parts that `span` touches, outer ones before those inside them. */
function partsAt(state: EditorState, span: Span): Parts {
  let index = indexes.get(state);
  if (index === undefined) {
    index = indexParts(state, state.selection.main);
    if (syntaxTreeAvailable(state, index.to)) indexes.set(state, index);
  }
  // A format may reach past the selected lines.
  if (!holds(index, span)) index = indexParts(state, span);
  const formats = new Set<TreeNode>();
  const wholes = new Set<Span>();
  const touches = (part: Span) => part.from < span.to && part.to > span.from;
  const last = state.doc.lineAt(span.to).number;
  for (let n = state.doc.lineAt(span.from).number; n <= last; n++) {
    const parts = index.lines.get(n);
    for (const node of parts?.formats ?? []) if (touches(node)) formats.add(node);
    for (const whole of parts?.wholes ?? []) if (touches(whole)) wholes.add(whole);
  }
  return { formats: [...formats], wholes: [...wholes] };
}

/** Whether one format of the name `name` lies around the whole of `span`. */
function around(state: EditorState, span: Span, name: string): boolean {
  return partsAt(state, span).formats.some((node) => node.name === name && holds(node, span));
}

/** What stands between the marks of a format. */
function withinMarks(node: TreeNode): Span {
  return { from: node.firstChild?.to ?? node.from, to: node.lastChild?.from ?? node.to };
}

/**
 * `span` with the whole of everything it cuts in two, again until nothing is cut. Inside a format
 * it may stay a part of its words, inside code or a link it is always the whole.
 */
function uncut(state: EditorState, span: Span): Span {
  let { from, to } = span;
  for (;;) {
    const { formats, wholes } = partsAt(state, { from, to });
    const cut = formats.filter((node) => !holds(withinMarks(node), { from, to }));
    const next = [...cut, ...wholes];
    const start = Math.min(from, ...next.map((part) => part.from));
    const end = Math.max(to, ...next.map((part) => part.to));
    if (start === from && end === to) return { from, to };
    from = start;
    to = end;
  }
}

/** `spans`, in order, with those that overlap as one. */
function joined(spans: readonly Span[]): Span[] {
  const result: Span[] = [];
  for (const span of spans) {
    const last = result.at(-1);
    if (last === undefined || span.from >= last.to) result.push(span);
    else {
      result[result.length - 1] = {
        from: Math.min(last.from, span.from),
        to: Math.max(last.to, span.to),
      };
    }
  }
  return result;
}

/** `span` up to the blanks around it. */
function wholeWords(state: EditorState, span: Span): Span {
  const first = state.doc.lineAt(span.from);
  const last = state.doc.lineAt(span.to);
  const before = first.text.slice(0, span.from - first.from);
  const after = last.text.slice(span.to - last.from);
  return uncut(state, {
    from: span.from - (/\S*$/.exec(before)?.[0].length ?? 0),
    to: span.to + (/^\S*/.exec(after)?.[0].length ?? 0),
  });
}

/**
 * What a format of words applies to: the selected text of each line, without its blanks at the
 * ends and the line's own mark ("- ", "## "), and nothing cut in two. A format or a link that
 * runs on over the end of a line makes one piece of its lines.
 */
function pieces(state: EditorState): Span[] {
  const { from, to } = state.selection.main;
  const spans: Span[] = [];
  for (let pos = from; pos <= to;) {
    const line = state.doc.lineAt(pos);
    const start = Math.max(from, line.from + textStart(line.text));
    const text = state.sliceDoc(start, Math.min(to, line.to));
    if (start <= to && text.trim() !== "") {
      const first = start + (text.length - text.trimStart().length);
      const piece = uncut(state, { from: first, to: first + text.trim().length });
      spans.push(piece);
    }
    pos = line.to + 1;
  }
  return joined(spans);
}

/** `span` without the marks of the formats that are exactly as long as it. */
function core(state: EditorState, span: Span): Span {
  let inner = span;
  for (const node of partsAt(state, span).formats) {
    if (node.from === inner.from && node.to === inner.to) inner = withinMarks(node);
  }
  return inner;
}

/** The link to a note the cursor or the selected words stand in, or that is selected itself. */
function linkSelected(state: EditorState): Span | null {
  const { main } = state.selection;
  if (main.empty) return linkAround(state, main);
  const [piece, ...more] = pieces(state);
  return piece === undefined || more.length > 0 ? null : linkAround(state, core(state, piece));
}

/** Whether every piece of the selection has the format. */
function hasInline(state: EditorState, format: Inline): boolean {
  const spans = pieces(state);
  return (
    spans.length > 0 && spans.every((span) => around(state, core(state, span), INLINE[format].node))
  );
}

/** The marks at both ends of a bold, slanted or struck node. */
function marksOf(node: TreeNode): Span[] {
  return [node.firstChild, node.lastChild].flatMap((mark) =>
    mark === null ? [] : [{ from: mark.from, to: mark.to }],
  );
}

/** How many words in `span` have a format other than `format`. */
function otherFormats(state: EditorState, span: Span, format: Inline | "link"): number {
  const own = format === "link" ? null : INLINE[format].node;
  return partsAt(state, span).formats.filter((node) => node.name !== own).length;
}

/**
 * Whether `change` does what its button says and leaves the other formats alone. Marks count only
 * beside the right neighbors (a blank, a word, other marks); elsewhere they would stay in the text
 * as mere characters and pile up with every click.
 */
function works(state: EditorState, change: TransactionSpec, format: Inline | "link"): boolean {
  const { state: next, changes } = state.update(change);
  const spans = pieces(state);
  const lines = {
    from: state.doc.lineAt(spans[0]?.from ?? 0).from,
    to: state.doc.lineAt(spans.at(-1)?.to ?? 0).to,
  };
  const after = { from: changes.mapPos(lines.from, -1), to: changes.mapPos(lines.to, 1) };
  treeAt(next, after.to);
  // Too long to look at in time: a click that does nothing would be worse.
  if (!syntaxTreeAvailable(next, after.to)) return true;
  const has = (at: EditorState) =>
    format === "link" ? linkSelected(at) !== null : hasInline(at, format);
  return (
    has(next) !== has(state) &&
    otherFormats(next, after, format) === otherFormats(state, lines, format)
  );
}

/** Takes the format away from every piece, or puts one pair of marks around each without it. */
function inlineFormat(state: EditorState, format: Inline): TransactionSpec | null {
  const { mark, node: name } = INLINE[format];
  const remove = hasInline(state, format);
  const spans = pieces(state).filter((span) => remove || !around(state, core(state, span), name));
  // The first way that works, at last the one around whole words.
  const ways = remove
    ? [spans]
    : [
        spans,
        spans.map((span) => core(state, span)),
        joined(spans.map((span) => wholeWords(state, span))),
      ];
  for (const way of ways) {
    // What has the format already would end the new marks early, so its own marks go.
    const gone = new Map<number, Span>();
    for (const span of way) {
      for (const node of partsAt(state, span).formats) {
        if (node.name === name) for (const each of marksOf(node)) gone.set(each.from, each);
      }
    }
    const marks = remove
      ? []
      : way.flatMap(({ from, to }) => [
          { from, insert: mark },
          { from: to, insert: mark },
        ]);
    const change = changed(state, [...marks, ...gone.values()], way[0] ?? state.selection.main);
    if (change === null) return null;
    if (works(state, change, format)) return change;
  }
  return null;
}

/** `changes` with the same words selected as before, or those of `piece` if only marks were. */
function changed(state: EditorState, changes: ChangeSpec[], piece: Span): TransactionSpec | null {
  if (changes.length === 0) return null;
  const set = state.changes(changes);
  // New marks stay outside of the selection.
  const mapped = ({ from, to }: Span) => ({ from: set.mapPos(from, 1), to: set.mapPos(to, -1) });
  const { main } = state.selection;
  let kept = mapped(main);
  if (kept.from >= kept.to && !main.empty) kept = mapped(piece);
  return {
    changes: set,
    selection: EditorSelection.single(kept.from, Math.max(kept.from, kept.to)),
    userEvent: "input.format",
  };
}

function lineFormat(state: EditorState, kind: LineKind): TransactionSpec {
  const { from, to, empty } = state.selection.main;
  const first = state.doc.lineAt(from);
  const last = state.doc.lineAt(to);
  const lines: string[] = [];
  for (let n = first.number; n <= last.number; n++) lines.push(state.doc.line(n).text);
  const next = toggleLinePrefix(lines, kind).join(state.lineBreak);
  const end = first.from + next.length;
  return {
    changes: { from: first.from, to: last.to, insert: next },
    selection: empty ? EditorSelection.cursor(end) : EditorSelection.single(first.from, end),
    userEvent: "input.format",
  };
}

/** Makes the selected words the title of a link; `null` where they cannot be one. */
function linkWords(state: EditorState): TransactionSpec | null {
  const [whole, ...more] = pieces(state);
  if (whole === undefined || more.length > 0) return null;
  // A title holds plain words only: no marks, code, addresses or other links.
  const piece = core(state, whole);
  const { formats, wholes } = partsAt(state, piece);
  if (wholes.length > 0 || !formats.every((node) => holds(node, piece))) return null;
  if (!linkable(state.sliceDoc(piece.from, piece.to))) return null;
  const change = changed(
    state,
    [
      { from: piece.from, insert: "[[" },
      { from: piece.to, insert: "]]" },
    ],
    piece,
  );
  return change !== null && works(state, change, "link") ? change : null;
}

/** Whether the selection can become a link to a note, or is one that can be taken away. */
export function canLink(state: EditorState): boolean {
  return linkSelected(state) !== null || linkWords(state) !== null;
}

function linkFormat(state: EditorState): TransactionSpec | null {
  const { main } = state.selection;
  const link = linkSelected(state);
  if (link !== null) {
    return changed(
      state,
      [
        { from: link.from - 2, to: link.from },
        { from: link.to, to: link.to + 2 },
      ],
      link,
    );
  }
  if (!main.empty) return linkWords(state);
  return {
    changes: { from: main.from, insert: "[[]]" },
    selection: EditorSelection.cursor(main.from + 2),
    userEvent: "input.format",
  };
}

/** A table goes neither into a table nor into code. */
export function canInsertTable(state: EditorState): boolean {
  return !inCodeBlock(state) && tableAt(state) === null;
}

/** The change that toggles `format` on the selection or the cursor's line; `null`: nothing to do. */
export function formatChange(state: EditorState, format: TextCommand): TransactionSpec | null {
  if (state.readOnly) return null;
  if (format === "heading" || format === "bullet" || format === "task") {
    return lineFormat(state, format);
  }
  if (format === "link") return linkFormat(state);
  if (format === "tip" || format === "important" || format === "warning") {
    // Neither into code or a table, nor into a box that is one already.
    const { from, to } = state.selection.main;
    if (!canInsertTable(state) || calloutsIn(state, from, to).length > 0) return null;
    return { ...calloutInsertion(state, format, from, to), userEvent: "input.format" };
  }
  if (format === "table") {
    // Below the selected lines: nothing written is replaced.
    const { to } = state.selection.main;
    const end = state.doc.lineAt(to).to;
    return canInsertTable(state) ? tableInsertion(state, end, end) : null;
  }
  const { main } = state.selection;
  if (!main.empty) return inlineFormat(state, format);
  const edit = toggleWrap(state.doc.toString(), main.from, main.to, INLINE[format].mark);
  return {
    changes: { from: edit.from, to: edit.to, insert: edit.insert },
    selection: EditorSelection.single(edit.selection.anchor, edit.selection.head),
    userEvent: "input.format",
  };
}

/** The formats the whole selection has: each of them would be taken away by its command. */
export function activeFormats(state: EditorState): ReadonlySet<Format> {
  const active = new Set<Format>();
  const { main } = state.selection;
  for (const format of ["bold", "italic", "strike"] as const) {
    if (hasInline(state, format)) active.add(format);
  }
  const lines = state.sliceDoc(state.doc.lineAt(main.from).from, state.doc.lineAt(main.to).to);
  for (const kind of ["heading", "bullet", "task"] as const) {
    if (hasLinePrefix(lines.split("\n"), kind)) active.add(kind);
  }
  if (linkSelected(state) !== null) active.add("link");
  return active;
}
