// Search and replace in the open note: a bar at the top of the editor, so every window that shows
// a note has it, private, shared or locked. noteSearch.ts finds the places; here they are drawn,
// stepped through and replaced. Written on CodeMirror alone: its own search package brings
// patterns, a panel and keys of its own, but no count of the places.
//
// The current place gets the cursor at its end, never a selection: a selection would bring the
// format bar and narrow the question of an AI chat. So Escape leaves the cursor where the search
// stood. Marks that are hidden (editorMarks.ts) show around it, also in a note that is read only.

import { isolateHistory, undo } from "@codemirror/commands";
import {
  EditorSelection,
  Prec,
  StateEffect,
  StateField,
  type EditorState,
  type Extension,
  type Range,
} from "@codemirror/state";
import {
  Decoration,
  EditorView,
  keymap,
  showPanel,
  ViewPlugin,
  type DecorationSet,
  type Panel,
  type ViewUpdate,
} from "@codemirror/view";

import { SECRET_ATTRIBUTES } from "./editorSecret";
import { createTranslator, detectLanguage, type MessageKey, type Translate } from "./i18n";
import { lineIcon, type IconShape } from "./lineIcon";
import {
  findAll,
  firstFrom,
  nearestFrom,
  queryFrom,
  stepped,
  type Place,
  type SearchFor,
} from "./noteSearch";
import {
  currentPlatform,
  endsComposition,
  findShortcutLabel,
  matchFindBarKey,
  type FindAction,
} from "./shortcuts";

// ---- State -------------------------------------------------------------------------------------

/** An open search. */
interface Find extends SearchFor {
  /** The second row, with the options and what to replace with, is open. */
  more: boolean;
  places: readonly Place[];
  /** The place the count names, -1 without any. */
  current: number;
  /** The search went to the current place; else it is the next one from the cursor. */
  reached: boolean;
}

const setFind = StateEffect.define<Find | null>();

function near(find: Omit<Find, "current" | "reached">, head: number): Find {
  const current = nearestFrom(find.places, head);
  return { ...find, current, reached: false };
}

const findField = StateField.define<Find | null>({
  create: () => null,
  update(find, tr) {
    for (const effect of tr.effects) if (effect.is(setFind)) return effect.value;
    if (find === null) return null;
    const next = tr.docChanged ? { ...find, places: findAll(tr.newDoc.toString(), find) } : find;
    if (tr.selection !== undefined) return near(next, tr.newSelection.main.head);
    if (!tr.docChanged) return find;
    // Changed from elsewhere: the search stays at its place as long as that is one.
    const pos = tr.changes.mapPos(find.places[find.current]?.from ?? 0, 1);
    const current = nearestFrom(next.places, pos);
    return { ...next, current, reached: find.reached && next.places[current]?.from === pos };
  },
});

/** The place the search went to; what stands there has to be in sight as it is written. */
export function foundSpan(state: EditorState): Place | null {
  const find = state.field(findField, false) ?? null;
  return (find?.reached === true ? find.places[find.current] : undefined) ?? null;
}

/** Whether the search went to a place that touches `from` to `to`. */
export function foundIn(state: EditorState, from: number, to: number): boolean {
  const span = foundSpan(state);
  return span !== null && span.from < to && span.to > from;
}

/** Whether an update moved the place the search stands at. */
export function foundMoved({ startState, state }: ViewUpdate): boolean {
  const [before, now] = [foundSpan(startState), foundSpan(state)];
  return before?.from !== now?.from || before?.to !== now?.to;
}

// ---- The places in the text --------------------------------------------------------------------

const anyPlace = Decoration.mark({ class: "cm-find-place" });
const currentPlace = Decoration.mark({ class: "cm-find-place cm-find-current" });

function marks(view: EditorView): DecorationSet {
  const find = view.state.field(findField);
  if (find === null || find.places.length === 0) return Decoration.none;
  const { places, current } = find;
  const ranges: Range<Decoration>[] = [];
  let last = -1;
  for (const { from, to } of view.visibleRanges) {
    // The one before may reach into sight.
    for (let at = Math.max(firstFrom(places, from) - 1, 0); at < places.length; at += 1) {
      const place = places[at];
      if (place === undefined || place.from >= to) break;
      // One that reaches over two visible stretches is met twice.
      if (at <= last || place.to <= from) continue;
      last = at;
      ranges.push((at === current ? currentPlace : anyPlace).range(place.from, place.to));
    }
  }
  return Decoration.set(ranges);
}

const placesPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = marks(view);
    }
    update(update: ViewUpdate) {
      if (
        update.viewportChanged ||
        update.docChanged ||
        update.startState.field(findField) !== update.state.field(findField)
      ) {
        this.decorations = marks(update.view);
      }
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

// ---- Commands ----------------------------------------------------------------------------------

/** Room above and below a place that comes into sight. */
const MARGIN = 40;

/** Goes to one of the places of `find`. */
function goTo(view: EditorView, find: Find, index: number): void {
  const place = find.places[index];
  if (place === undefined) {
    view.dispatch({ effects: setFind.of({ ...find, current: -1, reached: false }) });
    return;
  }
  const { from, to } = place;
  view.dispatch({
    selection: EditorSelection.cursor(to),
    effects: [
      setFind.of({ ...find, current: index, reached: true }),
      EditorView.scrollIntoView(EditorSelection.range(from, to), {
        y: "nearest",
        yMargin: Math.min(MARGIN, Math.floor(view.scrollDOM.clientHeight / 4)),
      }),
    ],
  });
}

/** Searches for something else, from the current place on. */
function searchFor(view: EditorView, wanted: Partial<SearchFor>): void {
  const find = view.state.field(findField);
  if (find === null) return;
  const next = { ...find, ...wanted };
  const places = findAll(view.state.doc.toString(), next);
  const pos = find.places[find.current]?.from ?? view.state.selection.main.head;
  goTo(view, { ...next, places }, nearestFrom(places, pos));
}

function step(view: EditorView, by: 1 | -1): void {
  const find = view.state.field(findField);
  if (find === null) return;
  // Not there yet: the place the count names comes first.
  const stay = by === 1 && !find.reached;
  goTo(view, find, stay ? find.current : stepped(find.current, find.places.length, by));
}

/** Replaces the current place and goes on; one the search did not reach yet is shown first. */
function replaceOne(view: EditorView, insert: string): boolean {
  const span = foundSpan(view.state);
  if (view.state.readOnly) return false;
  if (span === null) {
    step(view, 1);
    return false;
  }
  view.dispatch({
    changes: { from: span.from, to: span.to, insert },
    userEvent: "input.replace",
    annotations: isolateHistory.of("full"),
  });
  const find = view.state.field(findField);
  if (find !== null) goTo(view, find, nearestFrom(find.places, span.from + insert.length));
  return true;
}

/** Replaces every place as one step of the history; how many there were. */
function replaceAll(view: EditorView, insert: string): number {
  const find = view.state.field(findField);
  if (find === null || view.state.readOnly || find.places.length === 0) return 0;
  const { places } = find;
  view.dispatch({
    changes: places.map(({ from, to }) => ({ from, to, insert })),
    userEvent: "input.replace.all",
    annotations: isolateHistory.of("full"),
  });
  return places.length;
}

function close(view: EditorView): boolean {
  if (view.state.field(findField) === null) return false;
  const doc = view.dom.ownerDocument;
  const inBar = doc.activeElement?.closest(".cm-find") != null;
  view.dispatch({ effects: setFind.of(null) });
  if (inBar || doc.activeElement === doc.body) view.focus();
  return true;
}

// ---- The bar -----------------------------------------------------------------------------------

const PLATFORM = currentPlatform();

const ICONS = {
  more: [["path", { d: "M6 4l4 4-4 4" }]],
  previous: [["path", { d: "M4 10l4-4 4 4" }]],
  next: [["path", { d: "M4 6l4 4 4-4" }]],
  close: [["path", { d: "M4 4l8 8M12 4l-8 8" }]],
  replace: [
    ["path", { d: "M3 3v3.5a2 2 0 0 0 2 2h7.5" }],
    ["path", { d: "M10 6l2.5 2.5L10 11" }],
  ],
  replaceAll: [
    ["path", { d: "M3 2.5v7.5a2 2 0 0 0 2 2h7.5M3 5.5h9.5" }],
    ["path", { d: "M10.5 3.5l2 2-2 2M10.5 10l2 2-2 2" }],
  ],
} satisfies Record<string, readonly IconShape[]>;

/** A screen reader hears the count once the typing pauses. */
const SAY_AFTER_MS = 400;

/** The language of the window, read as `editorPlain.ts` does: no window has to hand texts over. */
function words(): Translate {
  return createTranslator(detectLanguage(document.documentElement.lang));
}

class FindBar implements Panel {
  readonly top = true;
  readonly dom: HTMLElement;
  private readonly t = words();
  private readonly query: HTMLInputElement;
  private readonly insert: HTMLInputElement;
  private readonly count: HTMLElement;
  private readonly status: HTMLElement;
  private readonly more: HTMLButtonElement;
  private readonly second: HTMLElement;
  private readonly matchCase: HTMLButtonElement;
  private readonly wholeWord: HTMLButtonElement;
  /** Everything that writes into the note. */
  private readonly writing: readonly HTMLElement[];
  /** What needs a place to go to. */
  private readonly steps: readonly HTMLButtonElement[];
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** Said instead of the count until something else is searched for. */
  private said: string | null = null;
  /**
   * Replacements Ctrl+Z takes back from here, until the person types in a field again or the text
   * changes in another way: then the last step of its history is not one of the bar.
   */
  private undoable = 0;
  /** The change of the text under way is one of the bar. */
  private changing = false;

  constructor(
    private readonly view: EditorView,
    private readonly remember: (query: string) => void,
  ) {
    const { t } = this;
    this.query = this.input("notes.searchShort");
    this.insert = this.input("find.with");
    this.count = this.element("span", "cm-find-count");
    this.count.setAttribute("aria-hidden", "true");
    this.status = this.element("span", "sr-only");
    this.status.setAttribute("role", "status");
    this.more = this.button("find.more", ICONS.more, () => {
      this.showMore();
    });
    this.more.classList.add("cm-find-more");
    const previous = this.button("find.previous", ICONS.previous, () => {
      step(view, -1);
    });
    const next = this.button("find.next", ICONS.next, () => {
      step(view, 1);
    });
    previous.title = this.withKeys("find.previous", "previous");
    next.title = this.withKeys("find.next", "next");
    const shut = this.button("find.close", ICONS.close, () => {
      close(view);
    });
    shut.title = t("common.withShortcut", { label: t("find.close"), keys: t("key.escape") });
    this.matchCase = this.option("find.matchCase", "matchCase", "Aa");
    this.wholeWord = this.option("find.wholeWord", "wholeWord", "ab");
    this.wholeWord.classList.add("cm-find-word");
    const one = this.button("find.replace", ICONS.replace, () => {
      this.replaceOne();
    });
    const all = this.button("find.replaceAll", ICONS.replaceAll, () => {
      this.replaceAll();
    });
    for (const button of [one, all]) {
      const name = this.element("span", "cm-find-name");
      name.textContent = button.title;
      button.append(name);
      button.classList.add("cm-find-replace");
    }
    this.steps = [previous, next, one, all];

    const first = this.element("div", "cm-find-row");
    const field = this.element("span", "cm-find-field");
    field.append(this.query, this.count);
    first.append(this.more, field, previous, next, shut);
    this.second = this.element("div", "cm-find-row");
    const target = this.element("span", "cm-find-field");
    target.append(this.insert);
    this.second.append(target, this.matchCase, this.wholeWord, one, all);
    this.writing = [target, one, all];

    this.dom = this.element("div", "cm-find");
    this.dom.setAttribute("role", "search");
    this.dom.setAttribute("aria-label", t("find.menu"));
    this.dom.append(first, this.second, this.status);
    // A click leaves the focus where it is, so typing and Enter go on.
    this.dom.addEventListener("mousedown", (event) => {
      if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
    });
    this.query.addEventListener("input", () => {
      this.typed();
      remember(this.query.value);
      searchFor(view, { query: this.query.value });
    });
    this.insert.addEventListener("input", () => {
      this.typed();
    });
    this.dom.addEventListener("keydown", (event) => {
      this.key(event);
    });
    this.draw();
  }

  update(update: ViewUpdate): void {
    if (update.docChanged && !this.changing) this.typed();
    if (
      update.startState.field(findField) !== update.state.field(findField) ||
      update.startState.readOnly !== update.state.readOnly
    ) {
      this.draw();
    }
  }

  destroy(): void {
    if (this.timer !== null) clearTimeout(this.timer);
  }

  /** The focus goes to the field the person needs next. */
  focus(action: "find" | "replace"): void {
    const find = this.view.state.field(findField);
    const replacing = action === "replace" && find?.query !== "" && !this.view.state.readOnly;
    const field = replacing ? this.insert : this.query;
    field.focus();
    field.select();
  }

  private element(tag: "div" | "span", className: string): HTMLElement {
    const made = this.view.dom.ownerDocument.createElement(tag);
    made.className = className;
    return made;
  }

  private input(label: MessageKey): HTMLInputElement {
    const made = this.view.dom.ownerDocument.createElement("input");
    made.type = "text";
    made.maxLength = 500;
    made.placeholder = this.t(label);
    made.setAttribute("aria-label", this.t(label));
    // A locked note's words end up here too, and spelling help is of no use in any search.
    for (const [name, value] of Object.entries(SECRET_ATTRIBUTES)) made.setAttribute(name, value);
    return made;
  }

  private button(
    label: MessageKey,
    icon: readonly IconShape[],
    run: () => void,
  ): HTMLButtonElement {
    const made = this.view.dom.ownerDocument.createElement("button");
    made.type = "button";
    made.title = this.t(label);
    made.setAttribute("aria-label", this.t(label));
    if (icon.length > 0) made.append(lineIcon(icon, 16));
    made.addEventListener("click", run);
    return made;
  }

  private option(
    label: MessageKey,
    name: "matchCase" | "wholeWord",
    sign: string,
  ): HTMLButtonElement {
    const made = this.button(label, [], () => {
      this.said = null;
      searchFor(this.view, { [name]: this.view.state.field(findField)?.[name] !== true });
    });
    made.classList.add("cm-find-option");
    made.append(sign);
    return made;
  }

  private withKeys(label: MessageKey, action: FindAction): string {
    const { t } = this;
    const keys = findShortcutLabel(action, PLATFORM, t);
    return t("common.withShortcut", { label: t(label), keys });
  }

  private showMore(): void {
    const find = this.view.state.field(findField);
    if (find === null) return;
    // What closes must not keep the focus.
    if (find.more && this.second.contains(this.dom.ownerDocument.activeElement)) this.query.focus();
    this.view.dispatch({ effects: setFind.of({ ...find, more: !find.more }) });
  }

  private typed(): void {
    this.said = null;
    this.undoable = 0;
  }

  private change<T>(run: () => T): T {
    this.changing = true;
    try {
      return run();
    } finally {
      this.changing = false;
    }
  }

  private replaceOne(): void {
    this.said = null;
    if (this.change(() => replaceOne(this.view, this.insert.value))) this.undoable += 1;
  }

  private replaceAll(): void {
    const count = this.change(() => replaceAll(this.view, this.insert.value));
    if (count === 0) return;
    this.undoable += 1;
    this.said = this.t("find.replaced", { count });
    this.draw();
  }

  private key(event: KeyboardEvent): void {
    const key = matchFindBarKey(event, PLATFORM);
    // Enter and Escape that end a composition (Japanese, Chinese) belong to the field alone:
    // nothing around the bar closes by them either.
    const composed = endsComposition(event);
    if (composed) event.stopPropagation();
    if (key === null || composed) return;
    const field = event.target instanceof HTMLInputElement ? event.target : null;
    if (key === "undo") {
      if (field !== null && this.undoable === 0) return;
      if (this.undoable > 0) this.undoable -= 1;
      this.said = null;
      if (!this.view.state.readOnly) this.change(() => undo(this.view));
    } else if (key === "close") close(this.view);
    // Enter on a button presses it.
    else if (field === null) return;
    else if (field === this.insert && key === "enter") this.replaceOne();
    else {
      this.said = null;
      step(this.view, key === "enter" ? 1 : -1);
    }
    event.preventDefault();
    event.stopPropagation();
  }

  private draw(): void {
    const find = this.view.state.field(findField);
    if (find === null) return;
    const { t } = this;
    const { readOnly } = this.view.state;
    if (this.query.value !== find.query) this.query.value = find.query;
    const total = find.places.length;
    const none = find.query !== "" && total === 0;
    const params = { index: find.current + 1, count: total };
    const long =
      this.said ?? (find.query === "" ? "" : none ? t("find.none") : t("find.count", params));
    // Too narrow for words, the bar shows the short form (styles.css).
    const short =
      this.said !== null || find.query === ""
        ? long
        : `${String(params.index)}/${String(params.count)}`;
    this.count.dataset.short = short;
    if (this.count.textContent !== long) this.count.textContent = long;
    this.say(long);
    this.dom.classList.toggle("cm-find-none", none);
    for (const button of this.steps) button.disabled = total === 0;
    const option = find.matchCase || find.wholeWord;
    this.more.classList.toggle("on", option && !find.more);
    this.more.setAttribute("aria-expanded", String(find.more));
    this.second.hidden = !find.more;
    this.matchCase.setAttribute("aria-pressed", String(find.matchCase));
    this.wholeWord.setAttribute("aria-pressed", String(find.wholeWord));
    // A note that is read only, for now or for good, is searched, not changed.
    const inWriting = this.writing.some((part) =>
      part.contains(this.dom.ownerDocument.activeElement),
    );
    for (const part of this.writing) part.hidden = readOnly;
    if (readOnly && inWriting) this.query.focus();
  }

  private say(text: string): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      if (this.status.textContent !== text) this.status.textContent = text;
    }, SAY_AFTER_MS);
  }
}

// ---- For the editor ----------------------------------------------------------------------------

export interface NoteFind {
  extension: Extension;
  run: (view: EditorView, action: FindAction) => void;
  /** Closes the bar; `false` when none is open. */
  close: (view: EditorView) => boolean;
  /** The focus is in the bar: a key typed there is not one for the text. */
  focused: (view: EditorView) => boolean;
}

/** The search of one editor. It remembers the last words for the next time, in memory only. */
export function noteFind(): NoteFind {
  let last = "";
  let bar: FindBar | null = null;
  const remember = (query: string) => {
    last = query;
  };
  const panel = (view: EditorView): Panel => (bar = new FindBar(view, remember));

  const open = (view: EditorView, action: FindAction) => {
    const { state } = view;
    const { main } = state.selection;
    const before = state.field(findField);
    const taken = main.empty ? null : queryFrom(state.sliceDoc(main.from, main.to));
    const more = action === "replace" || before?.more === true;
    if (before !== null && taken === null) {
      if (more !== before.more) view.dispatch({ effects: setFind.of({ ...before, more }) });
      return;
    }
    const query = taken ?? last;
    remember(query);
    const wanted = {
      query,
      more,
      matchCase: before?.matchCase ?? false,
      wholeWord: before?.wholeWord ?? false,
    };
    const places = findAll(state.doc.toString(), wanted);
    const find = near({ ...wanted, places }, main.head);
    // At the words just selected, or where the last search ended.
    const at = places.findIndex(({ from, to }) =>
      taken === null ? to === main.head : from === main.from,
    );
    if (at === -1) view.dispatch({ effects: setFind.of(find) });
    else goTo(view, find, at);
  };

  return {
    extension: [
      findField,
      placesPlugin,
      showPanel.compute([findField], (state) => (state.field(findField) === null ? null : panel)),
      // Before the editor's own Escape, which only drops a selection.
      Prec.high(keymap.of([{ key: "Escape", run: close, stopPropagation: true }])),
    ],
    run: (view, action) => {
      const step1 = action === "next" ? 1 : action === "previous" ? -1 : null;
      const find = view.state.field(findField);
      if (step1 !== null && (find?.query ?? last) !== "") {
        // Goes on without the bar taking the focus, as F3 does in every editor.
        if (find === null) open(view, action);
        step(view, step1);
        return;
      }
      open(view, action);
      bar?.focus(action === "replace" ? "replace" : "find");
    },
    close,
    focused: (view) => view.dom.ownerDocument.activeElement?.closest(".cm-find") != null,
  };
}
