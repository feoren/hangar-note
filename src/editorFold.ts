// Sections of a note folded away in the editor (ADR 0063), by a button behind a heading, Ctrl+. or
// the command search. Only what is drawn changes, never the text: saving, copying, printing, the
// search and every change from elsewhere work on the whole of it.
//
// CodeMirror's own `codeFolding` is not used: it opens a fold only for a cursor inside it, so an
// undo, a found word at the fold's edge or Backspace right below it would change text nobody sees.
// The rules here:
//   - A person's change that would take away hidden text does not happen: it opens the section
//     instead, and the same key does it the second time (`guard`).
//   - Dictated words are never lost to that: over a selection with hidden text they are written
//     behind it, and nothing is taken away (`openHidden`).
//   - Everything else that touches or goes to hidden text opens its section (`next`): undo, a
//     replacement, a found place, a jump, a proposal of the AI.
//   - The cursor never rests behind the mark of a folded section, where the End key would put it
//     and typing would write at the end of the hidden text.

import {
  EditorSelection,
  EditorState,
  Facet,
  MapMode,
  Prec,
  StateEffect,
  StateField,
  Transaction,
  type Extension,
  type Range,
  type RangeSet,
  type SelectionRange,
  type Text,
} from "@codemirror/state";
import {
  Decoration,
  Direction,
  EditorView,
  keymap,
  ViewPlugin,
  WidgetType,
  type BlockWrapper,
  type Command,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";

import { formatCount } from "./cursorStats";
import { chatPreview } from "./editorChat";
import { foundSpan } from "./editorFind";
import { lineShape } from "./headingScan";
import { detectLanguage, pluralKey, type PluralKey, type Translate } from "./i18n";
import { lineIcon, type IconShape } from "./lineIcon";
import {
  foldableTogether,
  headingAt,
  headingsOf,
  outlineEntries,
  sectionEnd,
  type FoldAction,
  type Heading,
  type OutlineStore,
} from "./outline";
import { currentPlatform, matchFoldShortcut } from "./shortcuts";

const PLATFORM = currentPlatform();

export interface FoldWords {
  /** The button behind an open section's heading. */
  fold: string;
  /** The mark of a folded one: "12 lines". */
  hidden: (lines: number) => string;
  /** Its name for screen readers: "Open section, 12 lines hidden". */
  open: (lines: number) => string;
  /** Said aloud once done. */
  folded: string;
  opened: string;
}

/** The words in the window's language, read as `editorDue` does. */
export function foldWords(t: Translate): FoldWords {
  const language = detectLanguage(document.documentElement.lang);
  const counted = (base: PluralKey, lines: number) =>
    t(pluralKey(language, base, lines), { count: formatCount(lines, language) });
  return {
    fold: t("section.fold"),
    hidden: (lines) => counted("section.hidden", lines),
    open: (lines) => counted("section.open", lines),
    folded: t("section.folded"),
    opened: t("section.opened"),
  };
}

export interface SectionOptions {
  words: FoldWords;
  /** Where the outline of the note reads its headings. */
  store: OutlineStore;
}

interface Fold {
  /** The end of the heading's line. */
  from: number;
  /** The end of the section's last line with text. */
  to: number;
}

// ---- The headings of the document ----------------------------------------------------------------

/** From this many changed lines on, reading the whole text again is as quick. */
const MANY_LINES = 200;

/** What decides the sections in the lines of a stretch; `null` for one too long to look at. */
function shapes(doc: Text, from: number, to: number): string | null {
  const first = doc.lineAt(from);
  const last = to <= first.to ? first.number : doc.lineAt(to).number;
  if (last - first.number > MANY_LINES) return null;
  const found: string[] = [];
  for (let number = first.number; number <= last; number += 1) {
    found.push(lineShape(doc.line(number).text));
  }
  return found.join("\n");
}

/**
 * The text is read again only when the shape of a line changed. Else the headings stand in the
 * lines they stood in: the same number of lines was put in for those taken out. Their places are
 * looked up by the line, as a place within a replaced stretch would move to its edge.
 */
const headingsField = StateField.define<readonly Heading[]>({
  create: (state) => headingsOf(state.doc.iterLines()),
  update: (headings, tr) => {
    if (!tr.docChanged) return headings;
    const shaped: boolean[] = [];
    tr.changes.iterChangedRanges((fromA, toA, fromB, toB) => {
      const before = shapes(tr.startState.doc, fromA, toA);
      shaped.push(before === null || before !== shapes(tr.newDoc, fromB, toB));
    });
    if (shaped.includes(true)) return headingsOf(tr.newDoc.iterLines());
    const { doc } = tr.startState;
    return headings.map((heading) => {
      const within = tr.changes.touchesRange(heading.from) !== false;
      const from = within
        ? tr.newDoc.line(doc.lineAt(heading.from).number).from
        : tr.changes.mapPos(heading.from, 1);
      return { ...heading, from };
    });
  },
});

export function headingsIn(state: EditorState): readonly Heading[] {
  return state.field(headingsField, false) ?? [];
}

/** What folding heading `index` hides; `null` for a section without text. */
function foldOf(state: EditorState, index: number): Fold | null {
  const headings = state.field(headingsField);
  const heading = headings[index];
  if (heading === undefined) return null;
  const from = state.doc.lineAt(heading.from).to;
  // The blank lines before the next heading stay, so the note keeps its rhythm.
  let line = state.doc.lineAt(Math.max(from, sectionEnd(headings, index, state.doc.length)));
  while (line.from > from && line.text.trim() === "") line = state.doc.line(line.number - 1);
  return line.to > from ? { from, to: line.to } : null;
}

// ---- What is folded ------------------------------------------------------------------------------

interface Folds {
  /** In the order of the text; a section folded within another one comes after it. */
  ranges: readonly Fold[];
  /** Those a selection takes along as a whole, as their marks show. */
  selected: readonly Fold[];
  drawn: DecorationSet;
}

const NOTHING: Folds = { ranges: [], selected: [], drawn: Decoration.none };

const addFolds = StateEffect.define<readonly Fold[]>();
/** Opens what touches the range; `null` opens everything. */
const openFolds = StateEffect.define<{ from: number; to: number } | null>();

const hides = ({ from, to }: Fold, position: number) => position > from && position < to;

/** Whether the selection stands in hidden text, so its section has to open. */
function holds(fold: Fold, { anchor, head, empty }: SelectionRange): boolean {
  return hides(fold, anchor) || hides(fold, head) || (empty && head === fold.to);
}

const sameFolds = (a: readonly Fold[], b: readonly Fold[]) =>
  a.length === b.length && a.every((fold, index) => fold === b[index]);

function draw(
  doc: Text,
  ranges: readonly Fold[],
  selected: readonly Fold[],
  words: FoldWords,
): Folds {
  if (ranges.length === 0) return NOTHING;
  const marks = ranges.map((fold): Range<Decoration> => {
    const { from, to } = fold;
    const lines = doc.lineAt(to).number - doc.lineAt(from).number;
    const widget = new FoldedWidget(lines, selected.includes(fold), words);
    return Decoration.replace({ widget }).range(from, to);
  });
  return { ranges, selected, drawn: Decoration.set(marks) };
}

function foldsField(words: FoldWords, fromOutside: (tr: Transaction) => boolean) {
  const next = (folds: Folds, tr: Transaction): Folds => {
    // A proposal shows its changes in the text: all of it has to be there.
    if (tr.state.field(chatPreview, false) != null) return NOTHING;
    let { ranges } = folds;
    if (tr.docChanged && ranges.length > 0) {
      const touched: { from: number; to: number }[] = [];
      if (!fromOutside(tr)) {
        tr.changes.iterChangedRanges((from, to) => {
          touched.push({ from, to });
        });
      }
      const headings = tr.state.field(headingsField);
      ranges = ranges
        .filter((fold) => !touched.some(({ from, to }) => to > fold.from && from <= fold.to))
        .flatMap(({ from, to }) => {
          // Replaced on both sides: another heading may stand at the edge it would move to.
          const start = tr.changes.mapPos(from, 1, MapMode.TrackDel);
          return start === null ? [] : [{ from: start, to: tr.changes.mapPos(to, -1) }];
        })
        // Still behind its heading, and no section that begins after it.
        .filter(({ from, to }) => {
          if (from >= to) return false;
          const line = tr.newDoc.lineAt(from);
          const index = headingAt(headings, from);
          return (
            line.to === from &&
            headings[index]?.from === line.from &&
            to <= sectionEnd(headings, index, tr.newDoc.length)
          );
        });
    }
    for (const effect of tr.effects) {
      if (effect.is(addFolds)) {
        const known = new Set(ranges.map(({ from }) => from));
        ranges = [...ranges, ...effect.value.filter(({ from }) => !known.has(from))].sort(
          (a, b) => a.from - b.from,
        );
      } else if (effect.is(openFolds)) {
        const { value } = effect;
        ranges =
          value === null ? [] : ranges.filter(({ from, to }) => to < value.from || from > value.to);
      }
    }
    if (tr.docChanged || tr.selection !== undefined) {
      const { ranges: selected } = tr.newSelection;
      ranges = ranges.filter((fold) => !selected.some((range) => holds(fold, range)));
    }
    const [before, found] = [foundSpan(tr.startState), foundSpan(tr.state)];
    if (found !== null && (found.from !== before?.from || found.to !== before.to)) {
      ranges = ranges.filter(({ from, to }) => found.to <= from || found.from >= to);
    }
    const selected = ranges.filter(({ from, to }) =>
      tr.newSelection.ranges.some((range) => range.from <= from && range.to >= to),
    );
    return sameFolds(ranges, folds.ranges) && sameFolds(selected, folds.selected)
      ? folds
      : draw(tr.newDoc, ranges, selected, words);
  };
  return StateField.define<Folds>({
    create: () => NOTHING,
    update: next,
    provide: (field) => [
      EditorView.decorations.from(field, (folds) => folds.drawn),
      EditorView.atomicRanges.of(
        (view) => view.state.field(field, false)?.drawn ?? Decoration.none,
      ),
    ],
  });
}

type FoldsField = ReturnType<typeof foldsField>;

/** A person's own change, by a key or the mouse, and not a command that means the whole text. */
function byHand(tr: Transaction): boolean {
  if (["input.replace", "input.untick"].some((own) => tr.isUserEvent(own))) {
    return false;
  }
  return ["input", "delete", "move"].some((own) => tr.isUserEvent(own));
}

/** Keeps hidden text and the cursor apart; undo and redo pass and open what they touch. */
function guard(field: FoldsField): Extension {
  return EditorState.transactionFilter.of((tr) => {
    const { startState } = tr;
    const ranges = startState.field(field, false)?.ranges ?? [];
    if (ranges.length === 0) return tr;
    if (tr.docChanged) {
      if (!byHand(tr)) return tr;
      const moves = tr.isUserEvent("move");
      const taken: { from: number; to: number }[] = [];
      tr.changes.iterChangedRanges((from, to) => {
        // Not what a program changes elsewhere meanwhile, such as an image that arrives.
        const own =
          moves || startState.selection.ranges.some((at) => from <= at.to && to >= at.from);
        if (own && to > from && ranges.some((fold) => to > fold.from && from <= fold.to)) {
          taken.push({ from, to });
        }
      });
      if (taken.length === 0) return tr;
      return { effects: taken.map((range) => openFolds.of(range)) };
    }
    const event = tr.annotation(Transaction.userEvent);
    if (tr.selection === undefined || (event !== "select" && event !== "select.pointer")) return tr;
    const behind = (range: SelectionRange) =>
      range.empty
        ? ranges.find((fold) => range.head > fold.from && range.head <= fold.to)
        : undefined;
    if (!tr.selection.ranges.some((range) => behind(range) !== undefined)) return tr;
    const moved = tr.selection.ranges.map((range) => {
      const fold = behind(range);
      return fold === undefined ? range : EditorSelection.cursor(fold.from);
    });
    return [
      tr,
      { selection: EditorSelection.create(moved, tr.selection.mainIndex), sequential: true },
    ];
  });
}

// ---- What is drawn -------------------------------------------------------------------------------

const CHEVRON: Readonly<Record<"open" | "folded", readonly IconShape[]>> = {
  open: [["path", { d: "M4.5 6.5 8 10l3.5-3.5" }]],
  folded: [["path", { d: "M6.5 4.5 10 8l-3.5 3.5" }]],
};

/** A button in the text: out of the Tab order, since every heading has one and Ctrl+. does it. */
function foldButton(className: string, label: string, expanded: boolean): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = className;
  button.contentEditable = "false";
  button.tabIndex = -1;
  button.title = label;
  button.setAttribute("aria-label", label);
  button.setAttribute("aria-expanded", String(expanded));
  button.append(lineIcon(CHEVRON[expanded ? "open" : "folded"], 14));
  // The cursor and the focus stay where they are.
  button.addEventListener("mousedown", (event) => {
    event.preventDefault();
  });
  return button;
}

class FoldedWidget extends WidgetType {
  constructor(
    readonly lines: number,
    readonly selected: boolean,
    readonly words: FoldWords,
  ) {
    super();
  }

  override eq(other: FoldedWidget): boolean {
    return (
      other.lines === this.lines && other.selected === this.selected && other.words === this.words
    );
  }

  toDOM(view: EditorView): HTMLElement {
    const { lines, words } = this;
    const className = this.selected ? "cm-folded cm-folded-on" : "cm-folded";
    const button = foldButton(className, words.open(lines), false);
    const said = document.createElement("span");
    said.textContent = words.hidden(lines);
    button.append(said);
    button.addEventListener("click", (event) => {
      event.preventDefault();
      const at = view.posAtDOM(button);
      open(view, { from: at, to: at }, words);
    });
    return button;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

class FoldWidget extends WidgetType {
  constructor(
    readonly here: boolean,
    readonly words: FoldWords,
  ) {
    super();
  }

  override eq(other: FoldWidget): boolean {
    return other.here === this.here && other.words === this.words;
  }

  toDOM(view: EditorView): HTMLElement {
    const button = foldButton(
      this.here ? "cm-fold cm-fold-here" : "cm-fold",
      this.words.fold,
      true,
    );
    button.addEventListener("click", (event) => {
      event.preventDefault();
      close(view, [headingAt(headingsIn(view.state), view.posAtDOM(button))], this.words);
    });
    return button;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

/** A heading keeps room for its button at the end of the line. */
const FOLDABLE = Decoration.line({ class: "cm-foldable" });

/** The buttons behind the headings in sight. */
function foldButtons(field: FoldsField, words: FoldWords): Extension {
  const build = (view: EditorView): DecorationSet => {
    const { state } = view;
    const headings = state.field(headingsField);
    const folded = new Set(state.field(field).ranges.map(({ from }) => from));
    const marks: Range<Decoration>[] = [];
    if (state.field(chatPreview, false) != null) return Decoration.none;
    for (const { from, to } of view.visibleRanges) {
      const start = state.doc.lineAt(from).from;
      for (
        let index = Math.max(headingAt(headings, start), 0);
        index < headings.length;
        index += 1
      ) {
        const heading = headings[index];
        if (heading === undefined || heading.from > to) break;
        if (heading.from < start) continue;
        const end = state.doc.lineAt(heading.from).to;
        if (folded.has(end) || end > to || foldOf(state, index) === null) continue;
        const { head } = state.selection.main;
        const here = head >= heading.from && head <= end;
        marks.push(
          FOLDABLE.range(heading.from),
          Decoration.widget({ widget: new FoldWidget(here, words), side: 1 }).range(end),
        );
      }
    }
    return Decoration.set(marks, true);
  };
  return ViewPlugin.define(
    (view) => ({
      buttons: build(view),
      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.selectionSet ||
          update.viewportChanged ||
          update.startState.field(field) !== update.state.field(field) ||
          update.startState.field(chatPreview, false) !== update.state.field(chatPreview, false)
        ) {
          this.buttons = build(update.view);
        }
      },
    }),
    { decorations: (plugin) => plugin.buttons },
  );
}

const theme = EditorView.theme({
  ".cm-fold, .cm-folded": {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    boxSizing: "border-box",
    minWidth: "24px",
    height: "24px",
    margin: "-3px 0 -3px 6px",
    padding: "0 4px",
    border: "0",
    borderRadius: "6px",
    backgroundColor: "transparent",
    color: "var(--note-muted)",
    fontFamily: "inherit",
    fontSize: "12px",
    fontWeight: "400",
    lineHeight: "1",
    verticalAlign: "middle",
    cursor: "pointer",
    userSelect: "none",
  },
  // Out of the line, which a selection paints up to its end: a strip would stand behind the unseen
  // button. In place it wraps with the last word, as the line keeps the room for it.
  ".cm-foldable": { paddingInlineEnd: "32px" },
  ".cm-fold": { position: "absolute", translate: "0 -1px", opacity: "0" },
  ".cm-line:hover > .cm-fold, .cm-fold.cm-fold-here, .cm-fold:focus-visible": { opacity: "1" },
  "@media (hover: none)": { ".cm-fold": { opacity: "1" } },
  ".cm-folded": {
    gap: "2px",
    padding: "0 8px 0 4px",
    backgroundColor: "color-mix(in srgb, var(--note-text) 8%, transparent)",
    color: "var(--note-text)",
  },
  ".cm-fold:hover, .cm-folded:hover": {
    backgroundColor: "color-mix(in srgb, var(--note-text) 14%, transparent)",
    color: "var(--note-text)",
  },
  // Within a selection it wears its color, as the text around it: the hidden lines go along.
  ".cm-folded.cm-folded-on, .cm-folded.cm-folded-on:hover": {
    backgroundColor: "var(--note-selection)",
  },
  ".cm-fold svg, .cm-folded svg": { flex: "none" },
});

// ---- Commands ------------------------------------------------------------------------------------

/** Where the commands find the field and the words of the note they are run on. */
const parts = Facet.define<{ field: FoldsField; words: FoldWords }>();
const partsOf = ({ state }: EditorView) => state.facet(parts)[0] ?? null;

/**
 * The frames of code and tables without those of hidden ones: a frame that begins in hidden text
 * would close around the line below it.
 */
export function shownFrames(
  { state }: EditorView,
  frames: RangeSet<BlockWrapper>,
): RangeSet<BlockWrapper> {
  const own = state.facet(parts)[0];
  const ranges = own === undefined ? [] : (state.field(own.field, false)?.ranges ?? []);
  if (ranges.length === 0) return frames;
  return frames.update({
    filter: (start) => !ranges.some(({ from, to }) => start > from && start <= to),
  });
}

/** Folds the sections of these headings; a cursor in one goes to the end of its heading. */
function close(view: EditorView, indexes: readonly number[], words: FoldWords): boolean {
  const { state } = view;
  // While a proposal is open, all of the text shows.
  if (state.field(chatPreview, false) != null) return false;
  const folds = indexes.flatMap((index) => foldOf(state, index) ?? []);
  if (folds.length === 0) return false;
  const { anchor, head } = state.selection.main;
  const around = folds.find(
    (fold) => holds(fold, state.selection.main) || (anchor !== head && hides(fold, head)),
  );
  view.dispatch({
    effects: [addFolds.of(folds), EditorView.announce.of(words.folded)],
    ...(around === undefined ? {} : { selection: EditorSelection.cursor(around.from) }),
  });
  return true;
}

function open(
  view: EditorView,
  range: { from: number; to: number } | null,
  words: FoldWords,
): boolean {
  view.dispatch({ effects: [openFolds.of(range), EditorView.announce.of(words.opened)] });
  return true;
}

/** Folds or opens the section the cursor stands in; `false` where there is none. */
function toggle(view: EditorView): boolean {
  const own = partsOf(view);
  if (own === null) return false;
  const { state } = view;
  const { head } = state.selection.main;
  const headings = state.field(headingsField);
  const index = headingAt(headings, head);
  const heading = headings[index];
  if (heading === undefined) return false;
  const end = state.doc.lineAt(heading.from).to;
  const folded = state.field(own.field).ranges.some(({ from }) => from === end);
  return folded ? open(view, { from: end, to: end }, own.words) : close(view, [index], own.words);
}

/** What the key and the command search do; `false` when there was nothing to do. */
export function foldSections(view: EditorView, action: FoldAction): boolean {
  const own = partsOf(view);
  if (own === null) return false;
  if (action === "toggle") return toggle(view);
  if (action === "foldAll") {
    return close(view, foldableTogether(headingsIn(view.state)), own.words);
  }
  if (view.state.field(own.field).ranges.length === 0) return false;
  return open(view, null, own.words);
}

/** The effects that open every section over `position`, and the one of a heading on its line. */
export function openAt(state: EditorState, position: number): StateEffect<unknown>[] {
  const line = state.doc.lineAt(Math.min(position, state.doc.length));
  return [openFolds.of({ from: line.from, to: line.to })];
}

/** The effect that opens what a range hides; `null` when all of it is in sight. */
export function openHidden(
  state: EditorState,
  range: { from: number; to: number },
): StateEffect<unknown> | null {
  const own = state.facet(parts)[0];
  const ranges = own === undefined ? [] : (state.field(own.field, false)?.ranges ?? []);
  return ranges.some(({ from, to }) => range.to > from && range.from < to)
    ? openFolds.of({ from: range.from, to: range.to })
    : null;
}

/** Steps over a folded section: from its heading the next place is the line below. */
const stepOver =
  (key: Direction): Command =>
  (view) => {
    const own = partsOf(view);
    const { main, ranges } = view.state.selection;
    if (own === null || !main.empty || ranges.length > 1 || view.textDirection !== key) {
      return false;
    }
    const fold = view.state.field(own.field).ranges.find(({ from }) => from === main.head);
    if (fold === undefined) return false;
    if (fold.to < view.state.doc.length) {
      view.dispatch({ selection: { anchor: fold.to + 1 }, scrollIntoView: true });
    }
    return true;
  };

// ---- The extension -------------------------------------------------------------------------------

/** How long typing pauses before the outline is told of new headings. */
const PAUSE_MS = 250;

/** Hands the headings to the outline: at once for a new text, after a pause while typing. */
function reporter(store: OutlineStore): Extension {
  return ViewPlugin.define((view) => {
    let timer: ReturnType<typeof setTimeout> | null = null;
    let told: readonly Heading[] | null = null;
    const tell = () => {
      timer = null;
      const { doc } = view.state;
      told = headingsIn(view.state);
      store.set({
        entries: outlineEntries(told, (from) => doc.lineAt(from).number - 1),
        lines: doc.lines,
      });
    };
    tell();
    return {
      update: (update: ViewUpdate) => {
        if (update.docChanged) {
          if (timer !== null) clearTimeout(timer);
          timer = setTimeout(tell, PAUSE_MS);
        } else if (update.selectionSet) store.moved();
      },
      destroy: () => {
        if (timer !== null) clearTimeout(timer);
      },
    };
  });
}

/** The sections of a note: its headings for the outline, and folding them. */
export function sections(
  { words, store }: SectionOptions,
  fromOutside: (tr: Transaction) => boolean,
): Extension {
  const field = foldsField(words, fromOutside);
  return [
    headingsField,
    field,
    guard(field),
    parts.of({ field, words }),
    foldButtons(field, words),
    reporter(store),
    EditorView.domEventHandlers({
      keydown: (event, view) => {
        if (!matchFoldShortcut(event, PLATFORM)) return false;
        event.preventDefault();
        if (!event.repeat) toggle(view);
        return true;
      },
    }),
    Prec.high(
      keymap.of([
        { key: "ArrowRight", run: stepOver(Direction.LTR) },
        { key: "Ctrl-ArrowRight", mac: "Alt-ArrowRight", run: stepOver(Direction.LTR) },
        { key: "ArrowLeft", run: stepOver(Direction.RTL) },
        { key: "Ctrl-ArrowLeft", mac: "Alt-ArrowLeft", run: stepOver(Direction.RTL) },
      ]),
    ),
    theme,
  ];
}
