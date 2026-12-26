// Quiet Markdown (ADR 0040): the marks of headings, bold, italic, struck text, inline code and note
// links are hidden, and the long address of an image folds into its name. Only decorations: the
// text never changes, and copying gives the Markdown.
//
// The marks show in every line the selection touches while the editor has the focus and can be
// written in, so what is edited is always in sight. A bullet is drawn as a dot everywhere, as a
// task is drawn as its box. Fenced code shows every character.
//
// Showing marks moves the text of a line. So nothing changes under a pressed mouse button: the
// click lands on the letter under the pointer, and the marks show once it is clear that no double
// click follows. For the same reason the marks wait a moment when the focus arrives, since a click
// into a window in the background brings the focus first and the press right after it.

import { syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  StateEffect,
  type EditorState,
  type Extension,
  type Range,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type MouseSelectionStyle,
  type ViewUpdate,
} from "@codemirror/view";

import { calloutLine, quotePrefix, type CalloutKind, CALLOUT_KINDS } from "./callouts";
import { codeTint } from "./codeColors";
import { CalloutTitle } from "./editorCallouts";
import { fileCards, FileWidget } from "./editorFiles";
import { fileLinks } from "./noteFiles";
import { foundIn, foundSpan } from "./editorFind";
import { LINK_DOUBLE_CLICK_MS, lineLinks } from "./links";
import { imageLinks } from "./noteImages";

/** A stretch of the text, from its start up to its end. */
export interface Span {
  from: number;
  to: number;
}

/** What the editor draws in place of a stretch of Markdown, or how it draws it. */
export interface QuietMark extends Span {
  kind: "mark" | "bullet" | "image" | "code" | "file" | "callout";
  /** The name an image's address folds into, or a callout's kind; empty for every other. */
  text: string;
}

export interface QuietOptions {
  /** `[[Title]]` is a link here; without it the brackets are plain text and stay. */
  links: boolean;
  /** The name of an image without an alternative text; `null` where images are not shown. */
  image: string | null;
}

/** Blocks whose characters all stay in sight. */
const CODE_BLOCKS = new Set(["FencedCode", "CodeBlock"]);
/** The marks that go, by the node they belong to. */
const INLINE_MARKS: Readonly<Record<string, string>> = {
  EmphasisMark: "Emphasis",
  StrikethroughMark: "Strikethrough",
  CodeMark: "InlineCode",
};

/** Syntax nodes that hold code, where nothing is a link. */
const CODE_NODES = new Set(["InlineCode", "FencedCode", "CodeBlock", "CodeText"]);

/** Whether the character at `pos` is part of code, inline or in a block. */
export function inCode(state: EditorState, pos: number): boolean {
  let node: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(
    state,
  ).resolveInner(pos, 1);
  for (; node !== null; node = node.parent) {
    if (CODE_NODES.has(node.name)) return true;
  }
  return false;
}

/** The whole lines the selection touches: there the marks stay in sight. */
export function touchedLines(state: EditorState): Span[] {
  return state.selection.ranges.map(({ from, to }) => ({
    from: state.doc.lineAt(from).from,
    to: state.doc.lineAt(to).to,
  }));
}

function touches(spans: readonly Span[], from: number, to: number): boolean {
  return spans.some((span) => from <= span.to && to >= span.from);
}

/** What is drawn differently in `visible`, in order; the marks in the lines `shown` stay. */
export function quietMarks(
  state: EditorState,
  visible: readonly Span[],
  shown: readonly Span[],
  options: QuietOptions,
): QuietMark[] {
  const { doc } = state;
  // By place: a node reaching over two visible stretches is met twice.
  const found = new Map<string, QuietMark>();
  const add = (kind: QuietMark["kind"], from: number, to: number, text = "") => {
    if (from < to) found.set(`${kind} ${String(from)}`, { kind, from, to, text });
  };
  /** Titles are shown letter by letter: `[[a *b* c]]` names a note with asterisks. */
  const titles: Span[] = [];
  for (const { from, to } of visible) {
    if (options.links) {
      for (let pos = from; pos <= to;) {
        const line = doc.lineAt(pos);
        for (const link of lineLinks(line.text)) {
          const start = line.from + link.from - 2;
          const end = line.from + link.to + 2;
          if (inCode(state, start)) continue;
          titles.push({ from: start, to: end });
          if (touches(shown, start, end)) continue;
          add("mark", start, start + 2);
          add("mark", end - 2, end);
        }
        pos = line.to + 1;
      }
    }
    syntaxTree(state).iterate({
      from,
      to,
      enter: (node) => {
        if (CODE_BLOCKS.has(node.name)) return false;
        // A callout's `>` go, and its first line reads as a symbol and a word (ADR 0078).
        if (node.name === "Blockquote" && node.node.parent?.name === "Document") {
          const first = doc.lineAt(node.from);
          const kind = calloutLine(first.text);
          if (kind === null) return;
          const end = Math.min(node.to, to);
          for (let pos = Math.max(node.from, from); pos <= end;) {
            const line = doc.lineAt(pos);
            pos = line.to + 1;
            if (touches(shown, line.from, line.to)) continue;
            if (line.number === first.number) add("callout", line.from, line.to, kind);
            else add("mark", line.from, line.from + (quotePrefix(line.text) ?? 0));
          }
          return;
        }
        if (node.name === "InlineCode") {
          add("code", node.from, node.to);
          return;
        }
        if (node.name === "Image") {
          if (options.image === null || touches(shown, node.from, node.to)) return false;
          const link = imageLinks(state.sliceDoc(node.from, node.to))[0];
          const whole = link?.from === 0 && link.to === node.to - node.from;
          if (!whole || doc.lineAt(node.from).to < node.to) return false;
          add("image", node.from, node.to, link.alt.trim() === "" ? options.image : link.alt);
          return false;
        }
        // An attached file's link stands as the file's card (ADR 0065).
        if (node.name === "Link" && state.facet(fileCards) !== null) {
          const link = fileLinks(state.sliceDoc(node.from, node.to))[0];
          if (link?.from === 0 && link.to === node.to - node.from) {
            if (!touches(shown, node.from, node.to)) add("file", node.from, node.to, link.path);
            return false;
          }
        }
        if (node.name === "ListMark") {
          const drawnAsBox = node.node.nextSibling?.name === "Task";
          const text = state.sliceDoc(node.from, node.to + 1);
          const asDot = !drawnAsBox && !foundIn(state, node.from, node.to);
          if (asDot && /^[-*+]\s$/.test(text)) add("bullet", node.from, node.to);
          return;
        }
        if (touches(shown, node.from, node.to)) return;
        const parent = node.node.parent;
        if (parent === null) return;
        if (node.name === "HeaderMark") {
          // The line under a heading ("===") stays: hidden, it would leave an unexplained gap.
          if (!parent.name.startsWith("ATXHeading")) return;
          const line = doc.lineAt(node.from);
          const before = state.sliceDoc(parent.from, node.from);
          const after = state.sliceDoc(node.to, line.to);
          if (node.from === parent.from) {
            // A heading without a word yet keeps its mark, or its line would look empty.
            if (/^[\s#]*$/.test(after)) return;
            add("mark", node.from, node.to + (/^\s+/.exec(after)?.[0].length ?? 0));
          } else if (!/^[\s#]*$/.test(before)) {
            add("mark", node.from - (/\s+$/.exec(before)?.[0].length ?? 0), node.to);
          }
          return;
        }
        const owner = INLINE_MARKS[node.name];
        if (owner === undefined || !parent.name.endsWith(owner)) return;
        if (titles.some((title) => node.from >= title.from && node.to <= title.to)) return;
        add("mark", node.from, node.to);
      },
    });
  }
  return [...found.values()].sort((a, b) => a.from - b.from);
}

// ---- Drawing -----------------------------------------------------------------------------------

/** The dot in place of a bullet's "-", "*" or "+". */
class BulletWidget extends WidgetType {
  override eq(): boolean {
    return true;
  }

  toDOM(view: EditorView): HTMLElement {
    const dot = view.dom.ownerDocument.createElement("span");
    dot.className = "cm-bullet";
    dot.textContent = "\u2022";
    return dot;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

/** The name an image's address folds into; the image itself stands below the line. */
class ImageNameWidget extends WidgetType {
  constructor(readonly name: string) {
    super();
  }

  override eq(other: ImageNameWidget): boolean {
    return other.name === this.name;
  }

  toDOM(view: EditorView): HTMLElement {
    const name = view.dom.ownerDocument.createElement("span");
    name.className = "cm-image-name";
    name.textContent = this.name;
    return name;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

const hidden = Decoration.replace({});
const bullet = Decoration.replace({ widget: new BulletWidget() });
const inlineCode = Decoration.mark({ class: "cm-inline-code" });

function drawn(state: EditorState, mark: QuietMark): Range<Decoration> {
  const { kind, from, to, text } = mark;
  const cards = state.facet(fileCards);
  if (kind === "file" && cards !== null) {
    const alone = state.doc.lineAt(from).text.trim() === state.sliceDoc(from, to);
    return Decoration.replace({ widget: new FileWidget(text, alone, cards) }).range(from, to);
  }
  if (kind === "code") return inlineCode.range(from, to);
  if (kind === "callout") {
    const box: CalloutKind = CALLOUT_KINDS.find((each) => each === text) ?? "note";
    return Decoration.replace({ widget: new CalloutTitle(box) }).range(from, to);
  }
  if (kind === "bullet") return bullet.range(from, to);
  if (kind === "image") {
    return Decoration.replace({ widget: new ImageNameWidget(text) }).range(from, to);
  }
  return hidden.range(from, to);
}

/** The marks may follow the selection again, after a press or once the focus settled. */
const released = StateEffect.define();

/** After a press the marks wait out a double click and the follow of a link (editor.ts). */
const AFTER_PRESS_MS = LINK_DOUBLE_CLICK_MS + 10;
/** After the focus arrived they wait for the press that may have brought it. */
const AFTER_FOCUS_MS = 120;

class QuietMarks {
  decorations: DecorationSet = Decoration.none;
  /** What the cursor steps over at once where it stands on hidden marks (read only). */
  atoms: DecorationSet = Decoration.none;
  /** The lines whose marks show. */
  private shown: readonly Span[];
  /** While a mouse button is down, and a moment after: `shown` stays as it is. */
  private held = false;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private stopListening: (() => void) | null = null;
  /** Where the last click put the cursor, once marks moved the text under the pointer since. */
  private clicked: { pos: number; moved: boolean } | null = null;

  constructor(
    private readonly view: EditorView,
    private readonly options: QuietOptions,
  ) {
    this.shown = this.wanted();
    this.draw();
  }

  private wanted(): readonly Span[] {
    const { state, hasFocus } = this.view;
    const lines = hasFocus && !state.readOnly ? touchedLines(state) : [];
    // The line a search stands in, too: its place may be in a mark or an address.
    const found = foundSpan(state);
    if (found === null) return lines;
    const { from, to } = state.doc.lineAt(found.from);
    return [...lines, { from, to }];
  }

  private draw() {
    const { state, visibleRanges } = this.view;
    const marks = quietMarks(state, visibleRanges, this.shown, this.options);
    const draw = (mark: QuietMark) => drawn(state, mark);
    this.decorations = Decoration.set(marks.map(draw), true);
    this.atoms = state.readOnly
      ? Decoration.set(marks.filter(({ kind }) => kind !== "code").map(draw), true)
      : Decoration.none;
  }

  update(update: ViewUpdate) {
    // Typing never waits: the line written in shows its marks at once.
    if (
      update.docChanged ||
      update.transactions.some((tr) => tr.effects.some((effect) => effect.is(released)))
    ) {
      this.stopWaiting();
      this.held = false;
    }
    if (update.docChanged) this.clicked = null;
    const before = this.shown;
    if (!this.held) this.shown = this.wanted();
    if (
      update.docChanged ||
      update.viewportChanged ||
      syntaxTree(update.startState) !== syntaxTree(update.state) ||
      !sameSpans(before, this.shown) ||
      update.startState.facet(fileCards) !== update.state.facet(fileCards) ||
      update.startState.readOnly !== update.state.readOnly
    ) {
      if (this.clicked !== null && !sameSpans(before, this.shown)) this.clicked.moved = true;
      this.draw();
    }
  }

  /** A mouse button went down: nothing moves until it is up and no double click followed. */
  press() {
    this.hold();
    const doc = this.view.dom.ownerDocument;
    const up = () => {
      this.stopListening?.();
      const { main } = this.view.state.selection;
      this.clicked = main.empty ? { pos: main.head, moved: false } : null;
      this.releaseAfter(AFTER_PRESS_MS);
    };
    // On the document: the button may come up anywhere, and dragging text ends without a release.
    doc.addEventListener("mouseup", up);
    doc.addEventListener("dragend", up);
    this.stopListening = () => {
      doc.removeEventListener("mouseup", up);
      doc.removeEventListener("dragend", up);
      this.stopListening = null;
    };
  }

  focused() {
    if (this.held) return;
    this.hold();
    this.releaseAfter(AFTER_FOCUS_MS);
  }

  /** A key: whatever waits is over, before the key is handled. */
  key() {
    this.clicked = null;
    if (this.timer !== null) this.release();
  }

  /**
   * The second press of a double click after the first one's marks moved the text: the word at the
   * first click, not the one that is under the pointer by now. `null`: the editor's own selection.
   */
  selectWord(event: MouseEvent): MouseSelectionStyle | null {
    const { view, clicked } = this;
    if (event.detail !== 2 || event.button !== 0 || clicked?.moved !== true) return null;
    const word = view.state.wordAt(clicked.pos);
    if (word === null) return null;
    return {
      get: (current) => {
        if (Math.hypot(current.clientX - event.clientX, current.clientY - event.clientY) < 5) {
          return EditorSelection.create([word]);
        }
        const pos = view.posAtCoords({ x: current.clientX, y: current.clientY }, false);
        const reached = view.state.wordAt(pos) ?? EditorSelection.cursor(pos);
        return EditorSelection.single(
          reached.from < word.from ? word.to : word.from,
          reached.from < word.from ? reached.from : Math.max(word.to, reached.to),
        );
      },
      update: () => false,
    };
  }

  destroy() {
    this.stopWaiting();
  }

  private hold() {
    this.stopWaiting();
    this.held = true;
  }

  private stopWaiting() {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.stopListening?.();
  }

  private releaseAfter(delay: number) {
    this.timer = setTimeout(() => {
      this.release();
    }, delay);
  }

  /** Lets the marks follow the selection; the cursor's line stays where it is on the screen. */
  private release() {
    const { view } = this;
    const top = () => view.coordsAtPos(view.state.selection.main.head)?.top ?? null;
    const before = top();
    view.dispatch({ effects: released.of(null) });
    if (before === null) return;
    view.requestMeasure({
      key: released,
      read: top,
      write: (after) => {
        if (after !== null && Math.abs(after - before) >= 1) {
          view.scrollDOM.scrollTop += after - before;
        }
      },
    });
  }
}

function sameSpans(a: readonly Span[], b: readonly Span[]): boolean {
  return (
    a.length === b.length &&
    a.every((span, index) => span.from === b[index]?.from && span.to === b[index].to)
  );
}

const quietTheme = EditorView.theme({
  // Without its marks, inline code is told apart by the tint of the code blocks. No padding: the
  // text would shift as the marks come and go.
  ".cm-inline-code": { borderRadius: "3px", backgroundColor: codeTint() },
  ".cm-bullet": { fontWeight: "700" },
});

/** Hides the marks of the Markdown outside the lines being edited. */
export function quietMarkdown(options: QuietOptions): Extension {
  const plugin = ViewPlugin.define((view) => new QuietMarks(view, options), {
    decorations: (value) => value.decorations,
    // Observers: they see the event before the editor moves the cursor, and take nothing from it.
    eventObservers: {
      mousedown() {
        this.press();
      },
      focus() {
        this.focused();
      },
      keydown() {
        this.key();
      },
    },
    provide: (self) => [
      // Where the marks are hidden under the cursor (read only), the arrow keys step over them.
      EditorView.atomicRanges.of((view) => view.plugin(self)?.atoms ?? Decoration.none),
      EditorView.mouseSelectionStyle.of(
        (view, event) => view.plugin(self)?.selectWord(event) ?? null,
      ),
    ],
  });
  return [plugin, quietTheme];
}
