// The Markdown editor of a note (CodeMirror 6), modeled on Hangar's notes editor. Live styling:
// bold shows bold, headings large, struck text struck through; the marks themselves are hidden
// outside the lines being edited (ADR 0040, editorMarks.ts), and the content stays plain Markdown.
// Task boxes (`- [ ]`) show as checkboxes you can click. Tab indents list items only; elsewhere it
// leaves the editor like any input field.
//
// Links to other notes (`[[Title]]`, ADR 0016) show as links, a missing target quieter and dotted.
// One click on a link's title follows it, unless the cursor stands in that link (then it is being
// edited) or the press selects (`plainClickOpens` in links.ts); Ctrl+click (Cmd+click) and Alt+Enter
// at the cursor follow it as well. Typing `[[` offers titles where the window knows them (the notes
// area; a sticky note learns nothing about other notes).
//
// Hidden characters (controls, zero width characters, direction marks, tags; hiddenChars.ts) show
// as a marked dot whose tooltip names them, so a copied code block holds nothing out of sight.
//
// The note's shortcuts (Ctrl+B and friends) are not bound here: they live in shortcuts.ts and the
// windows call `format` below (editorFormat.ts), as the bar over a selection does
// (editorFormatBar.ts). The same editor serves the sticky notes and the
// notes area; `load` puts another note in, `setReadOnly` locks it while the notes are read only.

import {
  autocompletion,
  closeCompletion,
  completionStatus,
  type Completion,
  type CompletionContext,
  type CompletionSource,
  startCompletion,
} from "@codemirror/autocomplete";
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentLess,
  indentMore,
  isolateHistory,
  redo,
  selectAll,
  undo,
} from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting, syntaxTree } from "@codemirror/language";
import {
  Compartment,
  EditorSelection,
  EditorState,
  StateEffect,
  type Extension,
  type Range,
  type RangeSet,
  Text,
  Annotation,
  Transaction,
} from "@codemirror/state";
import {
  BlockWrapper,
  Decoration,
  EditorView,
  highlightSpecialChars,
  keymap,
  placeholder,
  ViewPlugin,
  WidgetType,
  type DecorationSet,
  type ViewUpdate,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";

import { codeInk, codeTint } from "./codeColors";
import { countChars, countLines, type CursorStats } from "./cursorStats";
import {
  dueSuggestions,
  lineDue,
  localIso,
  parseIso,
  REPEATS,
  typedDue,
  type EditorDue,
  type EditorRepeat,
  type Rule,
} from "./dueDates";
import { roll, setRepeat, setTime, untickOffsets, type LineEdit } from "./recur";
import { calculations, takeCalculation, type EditorCalc } from "./editorCalc";
import { callouts } from "./editorCallouts";
import { codeColors } from "./editorCode";
import { dateHint, hideDateHint, takeDateHint, type DateHintWords } from "./editorDateHint";
import { dictationInsert } from "./dictation";
import {
  chatPreview,
  followCaret,
  lastChange,
  setChatPreview,
  watchScrolling,
  type ChatLabels,
} from "./editorChat";
import { formatChange, type TextCommand } from "./editorFormat";
import { closeFormatBar, formatBar, type EditorFormatBar } from "./editorFormatBar";
import { foundIn, foundMoved, noteFind } from "./editorFind";
import {
  foldSections,
  openAt,
  openHidden,
  sections,
  shownFrames,
  type SectionOptions,
} from "./editorFold";
import { cancelImageSize } from "./editorImageSize";
import {
  imagePaste,
  imagesRefused,
  pendingImages,
  shownImages,
  type EditorImages,
} from "./editorImages";
import { attachFile, fileAttach, type EditorFiles } from "./editorFiles";
import { linkSuggestionMarks, setSuggestions, type LinkSuggestions } from "./editorLinkSuggest";
import { inCode, quietMarkdown, touchedLines } from "./editorMarks";
import { markdownWhileLight } from "./editorPlain";
import { SECRET_ATTRIBUTES, secretText, type EditorSecret } from "./editorSecret";
import { acceptSlash, slashIcon, slashSource } from "./editorSlash";
import { snippetSource } from "./editorSnippets";
import { leaveTableBar, tables, tableTab } from "./editorTables";
import {
  codePointName,
  contextualHiddenChars,
  EDITOR_EXTRA_HIDDEN,
  HIDDEN_CONTEXT_UNITS,
} from "./hiddenChars";
import {
  LINK_DOUBLE_CLICK_MS,
  linkAt,
  lineLinks,
  normalizeTitle,
  plainClickOpens,
  restoreAfterFollow,
  typedLink,
  type LinkSpan,
} from "./links";
import { editorText, fencedBody, taskMarkOffset } from "./noteText";
import type { FoldAction } from "./outline";
import { lineIcon } from "./lineIcon";
import { lineNumberColumn } from "./lineNumberColumn";
import {
  isFollowClick,
  matchFollowLinkShortcut,
  type FindAction,
  type Platform,
} from "./shortcuts";
import { TEXT_STYLE_EVENT } from "./noteTextStyle";

/**
 * The style nonce Tauri put into index.html for this load, `null` without one (the dev server
 * serves the placeholder unchanged and applies no policy). CodeMirror writes its styles into
 * `<style>` elements, which `style-src 'self'` refuses without this nonce.
 */
export function styleNonce(doc: Document = document): string | null {
  const value =
    doc.querySelector<HTMLMetaElement>('meta[name="hangar-style-nonce"]')?.content.trim() ?? "";
  // Tauri's nonces are decimal numbers; the untouched placeholder is not one.
  return /^[0-9]+$/.test(value) ? value : null;
}

export interface NoteEditor {
  focus: () => void;
  /** Applies a formatting toggle to the selection or the current lines, or puts a box around. */
  format: (format: TextCommand) => void;
  /** The text as it stands, with LF line ends. */
  text: () => string;
  /** The main selection as places in `text()`. */
  selectionRange: () => { from: number; to: number };
  /** New content with an empty undo history (another note); cursor at the end. */
  load: (text: string) => void;
  /**
   * The same note as it was changed elsewhere: only what differs is replaced, so the cursor and
   * the scroll position stay. The undo history starts empty: older steps no longer know their
   * places in the new text. It is no edit of the person: `onChange` is silent.
   */
  update: (text: string) => void;
  /**
   * Ticks or unticks the task on line `index` (0-based); from the preview and the cards. Answers
   * the next date when a repeating task got its next turn (ADR 0046).
   */
  toggleTask: (index: number) => string | null;
  /** Read only: the text can be read, selected and copied, but not changed. */
  setReadOnly: (readOnly: boolean) => void;
  /**
   * Whether Ctrl+K has a text to link: words are selected in the text itself (not in its search
   * bar), it can be changed, and this window links notes. Else the key is free (ADR 0059).
   */
  linksSelection: () => boolean;
  /** Undo, redo or select all from a menu; the editor takes the focus back. */
  edit: (command: EditCommand) => void;
  /** Shows or hides the line numbers in place: text, cursor, selection and history stay. */
  setLineNumbers: (on: boolean) => void;
  /** "Attach file" (ADR 0065); nothing for a note that takes none or is read only. */
  attachFile: () => void;
  /** Draws the links again, after the notes they can name changed (ADR 0016). */
  refreshLinks: () => void;
  /** Which words to offer as links (ADR 0076); `null` offers none, as at the start. */
  suggestLinks: (config: LinkSuggestions | null) => void;
  /** Puts the cursor on line `index` (0-based; after a task's box) and scrolls it into view. */
  revealLine: (index: number) => void;
  /** Goes to the heading on line `index` (0-based), with its section below it (ADR 0063). */
  revealHeading: (index: number) => void;
  /** Folds sections away or opens them (ADR 0063); `false` when there was nothing to do. */
  foldSections: (action: FoldAction) => boolean;
  /**
   * The 0-based line one is at: the cursor's while it is in sight between `from` and `to` (the
   * page's edges on the screen), else the topmost one.
   */
  sectionLine: (sight: { from: number; to: number }) => number;
  /**
   * Unticks every ticked task (ADR 0024) as one change, so one undo brings all ticks back; code
   * blocks stay as they are. Answers how many were unticked: 0 while read only or with none.
   */
  untickAll: () => number;
  /**
   * Writes `next` over `expected` as one step of the history (the task board, ADR 0077); `false`
   * while read only or when the text is no longer `expected`.
   */
  apply: (expected: string, next: string) => boolean;
  /** Undo and redo for views that hide the editor. */
  history: (step: "undo" | "redo") => void;
  /** Pasted images still on their way into this note (ADR 0038), `null` without one. */
  pendingImages: () => Promise<void> | null;
  /**
   * Closes what lies over the text (Escape): the suggestions, the format bar over the selection,
   * or leaves the table's bar. `false` when there was none.
   */
  closeFormatBar: () => boolean;
  /** Opens the search of the note, with replacing on "replace", or goes on in it (F3). */
  find: (action: FindAction) => void;
  /** Closes the search (Escape), the cursor stays at its place; `false` when none is open. */
  closeFind: () => boolean;
  /** Ends a change of an image's size (ADR 0038, Escape); `false` when none is under way. */
  cancelImageSize: () => boolean;
  /**
   * Writes a dictated text at the cursor, over the selection, as one step of undo (ADR 0049).
   * `false` while read only.
   */
  dictate: (text: string) => boolean;
  /**
   * Opens a proposal of the AI (ADR 0050): the editor locks and the document stays as it is.
   * `dropped` runs once if the document changes or goes before the proposal is kept or ended.
   * `null` while read only.
   */
  chatBegin: (
    dropped: () => void,
    labels?: ChatLabels,
  ) => { text: string; selection: [number, number] | null } | null;
  /** Says how long the note is and whether a part of it is selected, now and on each change. */
  chatWatch: (listener: (note: { length: number; selected: boolean }) => void) => () => void;
  /** Drops the selection, so a question is about the whole note. */
  chatUnselect: () => void;
  /** Shows the whole note as proposed; `done`: the answer is complete. */
  chatShow: (next: string, done: boolean) => void;
  /** `false` while the window keeps the note read only, also under an open proposal. */
  chatWritable: () => boolean;
  /** Puts the finished proposal into the note as one step of the history. */
  chatKeep: () => boolean;
  /** Takes the proposal away; the note is as it was. */
  chatEnd: () => void;
  destroy: () => void;
}

/** What the editor needs for links to other notes (ADR 0016). */
export interface EditorLinks {
  /** Whether a note of that title exists; `null` where the window cannot know (a sticky note). */
  exists: (title: string) => boolean | null;
  /** A click, Ctrl+click or Alt+Enter on a link. */
  follow: (title: string) => void;
  /** Titles to offer after `[[`; without it nothing is offered. */
  suggest?: (typed: string) => string[];
  /** A link's tooltip. */
  hint: (title: string, exists: boolean | null) => string;
  platform: Platform;
}

/** The copy button of a code block (ADR 0024). */
export interface EditorCodeCopy {
  /** The button's name and tooltip: "Copy code". */
  label: string;
  /** What the button says for a moment after copying: "Copied". */
  copied: string;
  /** Puts the text on the clipboard; `true` when it got there. */
  copy: (text: string) => Promise<boolean>;
}

export type EditCommand = "undo" | "redo" | "selectAll";

const EDIT_COMMANDS = { undo, redo, selectAll } as const;

export interface EditorOptions {
  /** A locked note (ADR 0053): its own way onto the clipboard, and nothing learns its text. */
  secret?: EditorSecret;
  text: string;
  label: string;
  placeholder: string;
  /** Accessible name of a task checkbox. */
  taskLabel: string;
  onChange: (text: string) => void;
  onFocus: (focused: boolean) => void;
  readOnly?: boolean;
  /**
   * Line numbers at the left edge. The notes area shows them; a sticky note starts without them,
   * since a small note on the desktop has little width to spare, and turns them on in its status
   * line (`setLineNumbers`).
   */
  lineNumbers?: boolean;
  /**
   * Where the cursor stands, what is selected and how long the text is, for the status line
   * under the note. Called once the editor holds a text and whenever the selection or the text
   * changes; a long text is recounted only after typing pauses (`RECOUNT_DELAY_MS`).
   */
  onCursor?: (stats: CursorStats) => void;
  /** Links to other notes; without it `[[...]]` is plain text. */
  links?: EditorLinks;
  /** A copy button on every code block; without it code blocks have none. */
  codeCopy?: EditorCodeCopy;
  /**
   * The tooltip of a hidden character (hiddenChars.ts), given its code point as `U+202E`;
   * without it, CodeMirror's own English one.
   */
  hiddenChar?: (code: string) => string;
  /**
   * Due dates of tasks (ADR 0036): `@date` shown as a mark, and after `@` in a task line the
   * suggestions today, tomorrow, next Monday and "Pick a date". Without it, both are off.
   */
  due?: EditorDue;
  /**
   * The hint for a day written in words (ADR 0067); only where a task's reminder can come, so
   * never in shared or locked notes. Needs `due`.
   */
  dateHint?: DateHintWords;
  /** Results of calculations behind their `=` (ADR 0047); without it, none show. */
  calc?: EditorCalc;
  /** Images in the text (ADR 0038): shown below their line and taken from a paste. */
  images?: EditorImages;
  /** Attached files (ADR 0065), only together with `images`: cards, drops and "Attach file". */
  files?: EditorFiles;
  /** Instead of `images`, for a note that takes none: called when an image is pasted. */
  onImageRefused?: () => void;
  /** The headings for an outline and folding the sections (ADR 0063); without it, neither. */
  sections?: SectionOptions;
  /** The format bar over a selection (ADR 0040); without it, none shows. */
  formatBar?: EditorFormatBar;
}

/** Texts up to this many UTF-16 units are recounted at once; longer ones after a pause. */
const RECOUNT_AT_ONCE = 50_000;
const RECOUNT_DELAY_MS = 200;
/** The room above a heading the outline jumped to. */
export const HEADING_MARGIN = 16;

// Colors only via tokens (styles.css and the note's tone), so the theme switches without a new
// editor.
const highlight = HighlightStyle.define([
  { tag: tags.heading1, fontWeight: "700", fontSize: "1.3em" },
  { tag: tags.heading2, fontWeight: "700", fontSize: "1.15em" },
  { tag: [tags.heading3, tags.heading4, tags.heading5, tags.heading6], fontWeight: "700" },
  { tag: tags.strong, fontWeight: "700" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through" },
  { tag: [tags.link, tags.url], color: "var(--note-accent)", textDecoration: "underline" },
  { tag: tags.monospace, fontFamily: "var(--mono)" },
  { tag: tags.quote, fontStyle: "italic" },
  {
    tag: [tags.processingInstruction, tags.contentSeparator, tags.meta],
    color: "var(--note-muted)",
  },
  // Code inside fenced blocks (ADR 0024): few calm inks from the tokens (codeColors.ts).
  {
    tag: [tags.keyword, tags.operatorKeyword, tags.modifier, tags.self, tags.tagName],
    color: codeInk("keyword"),
  },
  {
    tag: [tags.string, tags.special(tags.string), tags.regexp, tags.attributeValue],
    color: codeInk("string"),
  },
  {
    tag: [tags.number, tags.bool, tags.null, tags.atom, tags.unit, tags.constant(tags.name)],
    color: codeInk("number"),
  },
  {
    tag: [tags.typeName, tags.className, tags.namespace, tags.attributeName, tags.annotation],
    color: codeInk("type"),
  },
  {
    tag: [tags.function(tags.variableName), tags.function(tags.propertyName), tags.macroName],
    fontWeight: "600",
  },
  { tag: [tags.comment, tags.docComment], color: "var(--note-muted)", fontStyle: "italic" },
  { tag: tags.invalid, textDecoration: "underline wavy" },
]);

/**
 * The font or size of the notes' text changed, or a font arrived (ADR 0042): the editor measures
 * again, so the cursor and the selection stay on their letters.
 */
const remeasure = ViewPlugin.define((view) => {
  const again = () => {
    view.requestMeasure();
  };
  const win = view.dom.ownerDocument.defaultView;
  const fonts = "fonts" in view.dom.ownerDocument ? view.dom.ownerDocument.fonts : undefined;
  win?.addEventListener(TEXT_STYLE_EVENT, again);
  fonts?.addEventListener("loadingdone", again);
  return {
    destroy: () => {
      win?.removeEventListener(TEXT_STYLE_EVENT, again);
      fonts?.removeEventListener("loadingdone", again);
    },
  };
});

const theme = EditorView.theme({
  "&": { height: "100%", color: "var(--note-text)", backgroundColor: "transparent" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "inherit", lineHeight: "1.5", overflow: "auto" },
  ".cm-content": { padding: "8px 14px 16px", caretColor: "var(--note-text)" },
  ".cm-line": { padding: "0" },
  ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--note-text)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
    backgroundColor: "var(--note-selection)",
  },
  ".cm-placeholder": { color: "var(--note-muted)" },
});

class TaskWidget extends WidgetType {
  constructor(
    readonly checked: boolean,
    readonly label: string,
  ) {
    super();
  }

  override eq(other: TaskWidget): boolean {
    return other.checked === this.checked && other.label === this.label;
  }

  toDOM(): HTMLElement {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = "cm-task";
    box.checked = this.checked;
    box.setAttribute("aria-label", this.label);
    // The text stays the single source: the box is drawn, the click changes "[ ]" in the text.
    box.tabIndex = -1;
    return box;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

function taskDecorations(view: EditorView, label: string): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(view.state).iterate({
      from,
      to,
      enter: (node) => {
        if (node.name !== "TaskMarker") return;
        const mark = view.state.sliceDoc(node.from, node.to);
        const checked = /\[[xX]\]/.test(mark);
        // A bullet before the box goes too ("- [ ]" reads as one checkbox); numbers stay.
        const line = view.state.doc.lineAt(node.from);
        const bullet = /^(\s*)[-*+]\s+\[/.exec(line.text);
        const start =
          bullet?.[1] !== undefined && line.from + bullet[0].length - 1 === node.from
            ? line.from + bullet[1].length
            : node.from;
        // A search that stands at the mark itself shows it.
        if (foundIn(view.state, start, node.to)) return;
        ranges.push(
          Decoration.replace({ widget: new TaskWidget(checked, label) }).range(start, node.to),
        );
        // The line through starts at the text, not at the space after the box.
        const text = view.state.sliceDoc(node.to, line.to);
        const textFrom = line.to - text.trimStart().length;
        if (checked && textFrom < line.to) {
          ranges.push(Decoration.mark({ class: "cm-task-done" }).range(textFrom, line.to));
        }
      },
    });
  }
  return Decoration.set(ranges, true);
}

/**
 * Flips "[ ]" and "[x]" at `from` (start of a task marker). Ticking a repeating task writes its
 * next turn above it in the same step, so one undo takes both back (ADR 0046); its next date is
 * answered.
 */
function flipTask(view: EditorView, from: number): { next: string | null } | null {
  // A dispatch is not stopped by `readOnly`, so a read-only note keeps its boxes as they are.
  if (view.state.readOnly) return null;
  const mark = view.state.sliceDoc(from, from + 3);
  if (!/^\[[ xX]\]$/.test(mark)) return null;
  const text = view.state.doc.toString();
  const rolled =
    mark[1] === " "
      ? roll(text, view.state.doc.lineAt(from).number - 1, localIso(new Date()))
      : null;
  const change = rolled === null ? null : changedRange(text, rolled.text);
  if (rolled !== null && change !== null) {
    view.dispatch({
      changes: change,
      userEvent: "input.toggle",
      annotations: isolateHistory.of("full"),
    });
    return { next: rolled.next };
  }
  view.dispatch({
    changes: { from: from + 1, to: from + 2, insert: mark[1] === " " ? "x" : " " },
    userEvent: "input.toggle",
  });
  return { next: null };
}

function taskPlugin(label: string) {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = taskDecorations(view, label);
      }
      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.viewportChanged ||
          foundMoved(update) ||
          syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = taskDecorations(update.view, label);
        }
      }
    },
    {
      decorations: (plugin) => plugin.decorations,
      eventHandlers: {
        mousedown: (event, view) => {
          const target = event.target;
          if (!(target instanceof HTMLElement) || !target.classList.contains("cm-task")) {
            return false;
          }
          event.preventDefault();
          // The widget may start at the bullet; the box itself is the "[" on that line.
          const line = view.state.doc.lineAt(view.posAtDOM(target));
          const offset = taskMarkOffset(line.text);
          return offset !== null && flipTask(view, line.from + offset - 1) !== null;
        },
      },
    },
  );
}

/** The links changed their targets (another note was made, renamed or deleted). */
const linksChanged = StateEffect.define();

/** Whether `head` stands in the link of `line` (from the line's start `at`), brackets included. */
function headIn(link: LinkSpan, at: number, head: number): boolean {
  return head >= at + link.from - 2 && head <= at + link.to + 2;
}

function linkDecorations(view: EditorView, links: EditorLinks): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const quiet = Decoration.mark({ class: "cm-note-link-mark" });
  const head = view.state.selection.main.head;
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = view.state.doc.lineAt(pos);
      for (const link of lineLinks(line.text)) {
        const start = line.from + link.from;
        const end = line.from + link.to;
        if (inCode(view.state, start)) continue;
        const exists = links.exists(link.target);
        ranges.push(quiet.range(start - 2, start));
        // The link the cursor stands in is being edited: a click there places the cursor.
        const classes = [
          "cm-note-link",
          ...(exists === false ? ["cm-note-link-missing"] : []),
          ...(headIn(link, line.from, head) ? ["cm-note-link-editing"] : []),
        ];
        ranges.push(
          Decoration.mark({
            class: classes.join(" "),
            attributes: {
              title: links.hint(link.target, exists),
              // Found by the link's preview (ADR 0069).
              "data-note-link": link.target,
            },
          }).range(start, end),
        );
        ranges.push(quiet.range(end, end + 2));
      }
      pos = line.to + 1;
    }
  }
  return Decoration.set(ranges, true);
}

/** The link at `pos` outside code, `null` without one. */
function linkAtPos(state: EditorState, pos: number): string | null {
  const line = state.doc.lineAt(pos);
  const link = linkAt(line.text, pos - line.from);
  if (link === null || inCode(state, line.from + link.from)) return null;
  return link.target;
}

/** A press on a link's line, waiting for its release to tell a click from a selection. */
interface LinkPress {
  x: number;
  y: number;
  target: string;
  button: number;
  shift: boolean;
  alt: boolean;
  ctrl: boolean;
  meta: boolean;
  clicks: number;
  onTitle: boolean;
  cursorInLink: boolean;
  /** The selection before the press, put back once the click follows the link. */
  before: EditorSelection;
}

function linkPlugin(links: EditorLinks) {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      press: LinkPress | null = null;
      timer: ReturnType<typeof setTimeout> | null = null;
      constructor(view: EditorView) {
        this.decorations = linkDecorations(view, links);
      }
      /** A follow waiting out a double click is dropped (another press, the editor gone). */
      cancel() {
        if (this.timer !== null) clearTimeout(this.timer);
        this.timer = null;
      }
      destroy() {
        this.cancel();
      }
      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.selectionSet ||
          update.viewportChanged ||
          syntaxTree(update.startState) !== syntaxTree(update.state) ||
          update.transactions.some((tr) => tr.effects.some((effect) => effect.is(linksChanged)))
        ) {
          this.decorations = linkDecorations(update.view, links);
        }
      }
    },
    {
      decorations: (plugin) => plugin.decorations,
      eventHandlers: {
        mousedown(event, view) {
          this.cancel();
          this.press = null;
          const pos = view.posAtCoords({ x: event.clientX, y: event.clientY });
          const target = pos === null ? null : linkAtPos(view.state, pos);
          if (target === null || pos === null) return false;
          if (isFollowClick(event, links.platform)) {
            event.preventDefault();
            links.follow(target);
            return true;
          }
          // Read before the editor moves the cursor: was the person editing this link?
          const line = view.state.doc.lineAt(pos);
          const link = linkAt(line.text, pos - line.from);
          const head = view.state.selection.main.head;
          this.press = {
            x: event.clientX,
            y: event.clientY,
            target,
            button: event.button,
            shift: event.shiftKey,
            alt: event.altKey,
            ctrl: event.ctrlKey,
            meta: event.metaKey,
            clicks: event.detail,
            onTitle:
              event.target instanceof Element && event.target.closest(".cm-note-link") !== null,
            cursorInLink: link !== null && headIn(link, line.from, head),
            before: view.state.selection,
          };
          return false;
        },
        keydown: (event, view) => {
          if (!matchFollowLinkShortcut(event)) return false;
          const target = linkAtPos(view.state, view.state.selection.main.head);
          if (target === null) return false;
          event.preventDefault();
          links.follow(target);
          return true;
        },
      },
      // An observer, not a handler: the editor's own mouse selection marks the release as handled,
      // and a handler would then never see it.
      eventObservers: {
        mouseup(event, view) {
          const press = this.press;
          this.press = null;
          if (press === null) return;
          const opens = plainClickOpens({
            ...press,
            moved: Math.hypot(event.clientX - press.x, event.clientY - press.y),
            selectionEmpty: view.state.selection.main.empty,
          });
          if (!opens) return;
          // The cursor the press put into the link goes back before the follow: left there, the
          // next click on the same link would count as editing it (a sticky note, a missing link).
          const placed = view.state.selection;
          this.timer = setTimeout(() => {
            this.timer = null;
            const back = restoreAfterFollow(press.before, placed, view.state.selection, (a, b) =>
              a.eq(b),
            );
            if (back !== null) view.dispatch({ selection: back });
            links.follow(press.target);
          }, LINK_DOUBLE_CLICK_MS);
        },
      },
    },
  );
}

// The suggestions in the note's tones, as the rest of the editor.
const completionTheme = EditorView.theme({
  ".cm-tooltip.cm-tooltip-autocomplete": {
    backgroundColor: "var(--note-bg)",
    color: "var(--note-text)",
    border: "1px solid color-mix(in srgb, var(--note-muted) 30%, transparent)",
    borderRadius: "6px",
    boxShadow: "0 6px 18px rgb(0 0 0 / 0.18)",
    padding: "4px 0",
  },
  ".cm-tooltip.cm-tooltip-autocomplete > ul": {
    fontFamily: "inherit",
    // A small sticky note is narrower and lower than CodeMirror's own sizes.
    minWidth: "min(250px, calc(100vw - 8px))",
    maxWidth: "calc(100vw - 8px)",
    maxHeight: "min(16em, 60vh)",
  },
  ".cm-tooltip.cm-tooltip-autocomplete > ul > li": {
    padding: "3px 12px",
  },
  // The "/" menu: an icon before each name, a value at the right, and the whole list in sight
  // where the window has room. Where it does not, a shadow at the edge says that it goes on.
  ".cm-tooltip.cm-tooltip-autocomplete > ul:has(.cm-slash-option)": {
    maxHeight: "min(24em, 60vh)",
    background: [
      "linear-gradient(var(--note-bg) 40%, transparent) top / 100% 24px no-repeat local",
      "linear-gradient(transparent, var(--note-bg) 60%) bottom / 100% 24px no-repeat local",
      "linear-gradient(color-mix(in srgb, var(--note-text) 28%, transparent), transparent) top / 100% 10px no-repeat scroll",
      "linear-gradient(transparent, color-mix(in srgb, var(--note-text) 28%, transparent)) bottom / 100% 10px no-repeat scroll",
      "var(--note-bg)",
    ].join(", "),
  },
  "& .cm-tooltip.cm-tooltip-autocomplete > ul > li.cm-slash-option": {
    display: "flex",
    // In a narrow window a value goes below its name rather than out of sight.
    flexWrap: "wrap",
    alignItems: "center",
    columnGap: "8px",
  },
  ".cm-slash-icon": { flex: "none", color: "var(--note-muted)" },
  ".cm-slash-option .cm-completionDetail": {
    marginLeft: "auto",
    paddingLeft: "8px",
    fontStyle: "normal",
    fontVariantNumeric: "tabular-nums",
    color: "var(--note-muted)",
  },
  ".cm-tooltip-autocomplete ul li[aria-selected]": {
    backgroundColor: "var(--note-selection)",
    color: "var(--note-text)",
  },
});

/** Offers titles after `[[` and closes the link with `]]` once one is chosen. */
function linkSource(suggest: (typed: string) => string[]): CompletionSource {
  return (context: CompletionContext) => {
    const line = context.state.doc.lineAt(context.pos);
    const typed = typedLink(context.state.sliceDoc(line.from, context.pos));
    if (typed === null || inCode(context.state, context.pos)) return null;
    const titles = suggest(typed);
    if (titles.length === 0) return null;
    return {
      from: context.pos - typed.length,
      to: context.pos,
      filter: false,
      options: titles.map((title) => ({
        label: title,
        apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
          const close = view.state.sliceDoc(to, to + 2) === "]]" ? "" : "]]";
          view.dispatch({
            changes: { from, to, insert: `${title}${close}` },
            selection: EditorSelection.cursor(from + title.length + 2),
            userEvent: "input.complete",
          });
        },
      })),
    };
  };
}

// ---- Due dates (ADR 0036) ----------------------------------------------------------------------

/** A repeat word in words, in place of the word outside the lines being edited. */
class RepeatWidget extends WidgetType {
  constructor(readonly words: string) {
    super();
  }

  override eq(other: RepeatWidget): boolean {
    return other.words === this.words;
  }

  toDOM(view: EditorView): HTMLElement {
    const badge = view.dom.ownerDocument.createElement("span");
    badge.className = "cm-due";
    badge.textContent = this.words;
    return badge;
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

/**
 * The date in a task line, with its time, drawn as a quiet badge over the text as it is typed; a
 * repeat word shows in words outside the lines being edited (ADR 0046).
 */
function dueDecorations(view: EditorView, due: EditorDue): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const shown = view.hasFocus && !view.state.readOnly ? touchedLines(view.state) : [];
  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = view.state.doc.lineAt(pos);
      const mark = lineDue(line.text);
      if (mark !== null && !inCode(view.state, line.from + mark.from)) {
        const title = due.title(mark.date, mark.time);
        ranges.push(
          Decoration.mark({ class: "cm-due", attributes: { title } }).range(
            line.from + mark.from,
            line.from + mark.to,
          ),
        );
        const word = mark.repeat;
        if (word !== null && due.repeat !== undefined) {
          const editing =
            shown.some((span) => span.from <= line.to && span.to >= line.from) ||
            foundIn(view.state, line.from + word.from, line.from + word.to);
          const range = [line.from + word.from, line.from + word.to] as const;
          ranges.push(
            editing
              ? Decoration.mark({
                  class: "cm-due",
                  attributes: { title: due.repeat.label(word) },
                }).range(...range)
              : Decoration.replace({
                  widget: new RepeatWidget(due.repeat.label(word)),
                }).range(...range),
          );
        }
      }
      pos = line.to + 1;
    }
  }
  return Decoration.set(ranges, true);
}

function duePlugin(due: EditorDue) {
  return ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(view: EditorView) {
        this.decorations = dueDecorations(view, due);
      }
      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.viewportChanged ||
          update.selectionSet ||
          update.focusChanged ||
          foundMoved(update) ||
          syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = dueDecorations(update.view, due);
        }
      }
    },
    { decorations: (plugin) => plugin.decorations },
  );
}

/**
 * The system's own date or time field under the cursor, for "Pick a date" and "Pick a time": a
 * small field with the browser's picker open. A typed value is taken with Enter or on leaving
 * the field, as half of it is a value already; a day picked in the calendar at once. Escape
 * closes without writing. `chosen` writes the value. The text stays the single source: the
 * field only hands back a value.
 */
function pickValue(
  view: EditorView,
  at: number,
  type: "date" | "time",
  label: string,
  chosen: (value: string) => void,
): void {
  const doc = view.dom.ownerDocument;
  const input = doc.createElement("input");
  input.type = type;
  input.className = "cm-due-picker";
  input.setAttribute("aria-label", label);
  const place = view.coordsAtPos(at);
  input.style.left = `${String(Math.round(place?.left ?? 0))}px`;
  input.style.top = `${String(Math.round((place?.bottom ?? 0) + 4))}px`;
  const before = view.state.doc;
  let typing = false;
  let closed = false;
  // Removing a focused field blurs it, so only the first call does anything.
  const close = (take: boolean, refocus: boolean) => {
    if (closed) return;
    closed = true;
    // Not into a text that changed meanwhile: it may be another note's by now.
    if (take && input.value !== "" && view.state.doc === before) chosen(input.value);
    input.remove();
    if (refocus) view.focus();
  };
  input.addEventListener("change", () => {
    // A time's picker reports the hour before the minutes are chosen, so it never counts alone.
    if (type === "date" && !typing) close(true, true);
  });
  input.addEventListener("keydown", (event) => {
    if (event.key !== "Escape" && event.key !== "Enter") {
      typing = true;
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    close(event.key === "Enter", true);
  });
  input.addEventListener("blur", () => {
    close(true, false);
  });
  view.dom.append(input);
  input.focus();
  try {
    input.showPicker();
  } catch {
    // Not every WebView opens the calendar by itself; the field is usable with the keyboard.
  }
}

/** "Pick a date": the chosen day is written where the `@` stands. */
function pickDate(view: EditorView, at: number, due: EditorDue): void {
  pickValue(view, at, "date", due.pickLabel, (day) => {
    if (parseIso(day) === null || view.state.sliceDoc(at - 1, at) !== "@") return;
    view.dispatch({
      changes: { from: at, insert: day },
      selection: EditorSelection.cursor(at + day.length),
      userEvent: "input.complete",
    });
  });
}

/** The times offered beside a date. */
const OFFERED_TIMES = ["09:00", "12:00", "18:00"];

/** Writes what `edit` makes of the line at `pos`; `false` when it makes nothing of it. */
function editLine(
  view: EditorView,
  pos: number,
  edit: (line: string, at: number) => LineEdit | null,
): boolean {
  const line = view.state.doc.lineAt(pos);
  const made = edit(line.text, pos - line.from);
  if (made === null) return false;
  view.dispatch({
    changes: changedRange(line.text, made.line) === null ? [] : offset(line, made.line),
    selection: EditorSelection.cursor(line.from + made.cursor),
    userEvent: "input.complete",
  });
  return true;
}

/** The one change that turns the line into `next`. */
function offset(line: { from: number; text: string }, next: string) {
  const change = changedRange(line.text, next);
  return change === null
    ? []
    : { from: line.from + change.from, to: line.from + change.to, insert: change.insert };
}

/**
 * The times and repeat words after `@` in a task line, in words (ADR 0046): times only beside an
 * `@` date, repeats also without one (today's date is written with them).
 */
function repeatOptions(
  words: EditorRepeat,
  dated: boolean,
  matches: (label: string, word?: string) => boolean,
): Completion[] {
  // `from` stands behind the `@`; the typed word goes with it.
  const times: Completion[] = !dated
    ? []
    : [
        ...OFFERED_TIMES.map((time) => ({ time, label: words.at(time) }))
          .filter(({ label }) => matches(label))
          .map(({ time, label }) => ({
            label,
            apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
              editLine(view, from, (line, at) => setTime(line, at - 1, at + to - from, time));
            },
          })),
        ...(matches(words.pickTime)
          ? [
              {
                label: words.pickTime,
                apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
                  if (to > from) view.dispatch({ changes: { from, to } });
                  pickValue(view, from, "time", words.timeLabel, (time) => {
                    if (
                      !/^\d{2}:\d{2}$/.test(time) ||
                      view.state.sliceDoc(from - 1, from) !== "@"
                    ) {
                      return;
                    }
                    editLine(view, from, (line, at) => setTime(line, at - 1, at, time));
                  });
                },
              },
            ]
          : []),
      ];
  const rules: Completion[] = REPEATS.map((repeat) => ({
    repeat,
    label: words.label({ repeat, day: null } satisfies Rule),
  }))
    .filter(({ repeat, label }) => matches(label, repeat))
    .map(({ repeat, label }) => ({
      label,
      apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
        editLine(view, from, (line, at) =>
          setRepeat(line, at - 1, at + to - from, repeat, localIso(new Date())),
        );
      },
    }));
  return [...times, ...rules];
}

/**
 * Offers today, tomorrow, the next Monday and "Pick a date" after `@` in a task line, and times
 * and repeats; where the line has a date already, those come first.
 */
function dueSource(due: EditorDue): CompletionSource {
  return (context: CompletionContext) => {
    if (context.state.readOnly) return null;
    const line = context.state.doc.lineAt(context.pos);
    const found = typedDue(context.state.sliceDoc(line.from, context.pos));
    // The `@` before what was typed: at the end of an unclosed code block the position itself
    // lies after the block's last character.
    if (found === null || inCode(context.state, context.pos - found.typed.length - 1)) return null;
    const typed = found.typed.toLowerCase();
    const matches = (label: string, word?: string) =>
      typed === "" ||
      word?.startsWith(typed) === true ||
      label
        .toLowerCase()
        .split(/\s+/)
        .some((part) => part.startsWith(typed));
    const days: Completion[] = dueSuggestions(localIso(new Date()))
      .filter((day) => matches(due.labels[day.kind]))
      .map((day) => ({ label: due.labels[day.kind], detail: day.date, apply: day.date }));
    const dates: Completion[] = matches(due.labels.pick)
      ? [
          ...days,
          {
            label: due.labels.pick,
            apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
              // Only what was typed after the `@` goes; the calendar brings the day.
              if (to > from) view.dispatch({ changes: { from, to } });
              pickDate(view, from, due);
            },
          },
        ]
      : days;
    const mark = lineDue(line.text);
    const dated = mark !== null && line.text[mark.from] === "@";
    const more = due.repeat === undefined ? [] : repeatOptions(due.repeat, dated, matches);
    const options = dated ? [...more, ...dates] : [...dates, ...more];
    if (options.length === 0) return null;
    return { from: context.pos - found.typed.length, to: context.pos, filter: false, options };
  };
}

/**
 * The suggestions: titles after `[[`, days after `@` in a task line, the "/" menu and the text
 * snippets after `;` (ADR 0072). One
 * `autocompletion` serves them all, since a state takes only one configuration.
 */
function completions(
  suggestTitles: ((typed: string) => string[]) | undefined,
  due: EditorDue | undefined,
  links: boolean,
): Extension {
  const sources: CompletionSource[] = [slashSource({ links }), snippetSource()];
  if (suggestTitles !== undefined) sources.push(linkSource(suggestTitles));
  if (due !== undefined) sources.push(dueSource(due));
  return [
    autocompletion({
      override: sources,
      icons: false,
      activateOnTyping: true,
      optionClass: (option) =>
        option.type === "slash" || option.type === "snippet-text" ? "cm-slash-option" : "",
      addToOptions: [{ render: slashIcon, position: 20 }],
    }),
    completionTheme,
  ];
}

// ---- Code blocks (ADR 0024) --------------------------------------------------------------------

// A fenced code block sits on a faint tint of the note's text color, in the monospaced font; its
// copy button waits in the top right corner and shows while the pointer is over the block, the
// cursor stands in it, or the button has the keyboard focus.
const codeTheme = EditorView.theme({
  ".cm-code-block": {
    position: "relative",
    // No vertical margin: CodeMirror does not count it, and clicks below would miss their line.
    margin: "0",
    padding: "2px 10px",
    borderRadius: "6px",
    backgroundColor: codeTint(),
  },
  ".cm-code-line": { fontFamily: "var(--mono)", fontSize: "0.92em" },
  ".cm-code-copy": {
    position: "absolute",
    top: "3px",
    insetInlineEnd: "4px",
    display: "inline-flex",
    alignItems: "center",
    gap: "4px",
    minWidth: "26px",
    height: "26px",
    padding: "0 6px",
    border: "1px solid color-mix(in srgb, var(--note-muted) 35%, transparent)",
    borderRadius: "6px",
    backgroundColor: "var(--note-bg, transparent)",
    color: "var(--note-muted)",
    fontFamily: "inherit",
    fontSize: "12px",
    lineHeight: "1",
    cursor: "pointer",
    opacity: "0",
    userSelect: "none",
  },
  ".cm-code-copy svg": { flex: "none" },
  ".cm-code-copy:hover": { color: "var(--note-text)" },
  ".cm-code-copy:focus-visible": {
    outline: "2px solid var(--note-accent)",
    outlineOffset: "1px",
  },
  ".cm-code-block:hover .cm-code-copy, .cm-code-block-active .cm-code-copy, .cm-code-copy:focus-visible, .cm-code-copy.cm-code-copied":
    { opacity: "1" },
  ".cm-code-copied": { color: "var(--note-text)" },
});

/** A 14 px line icon: two sheets for "copy", a check for "copied". */
function copyIcon(copied: boolean): SVGSVGElement {
  return lineIcon(
    copied
      ? [["path", { d: "M3.5 8.5l3 3 6-7" }]]
      : [
          ["rect", { x: "5.5", y: "5.5", width: "8", height: "8", rx: "1.5" }],
          ["path", { d: "M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2" }],
        ],
    14,
  );
}

/** How long the copy button says "Copied". */
const COPIED_MS = 1500;

/** The content of the fenced code block that starts on the line at `pos`, `null` without one. */
function codeBodyAt(state: EditorState, pos: number): string | null {
  const line = state.doc.lineAt(pos);
  const ends: number[] = [];
  syntaxTree(state).iterate({
    from: line.from,
    to: line.to,
    enter: (node) => {
      if (ends.length > 0) return false;
      if (node.name !== "FencedCode" || node.from < line.from || node.from > line.to) return;
      ends.push(state.doc.lineAt(node.to).to);
      return false;
    },
  });
  const end = ends[0];
  return end === undefined ? null : fencedBody(state.sliceDoc(line.from, end));
}

class CopyWidget extends WidgetType {
  constructor(readonly copy: EditorCodeCopy) {
    super();
  }

  override eq(other: CopyWidget): boolean {
    return other.copy.label === this.copy.label && other.copy.copied === this.copy.copied;
  }

  toDOM(view: EditorView): HTMLElement {
    const { label, copied } = this.copy;
    const button = document.createElement("button");
    button.type = "button";
    button.className = "cm-code-copy";
    // Outside the editable text, so the button takes the keyboard focus as any button does.
    button.contentEditable = "false";
    const said = document.createElement("span");
    let timer: ReturnType<typeof setTimeout> | null = null;
    const show = (done: boolean) => {
      button.classList.toggle("cm-code-copied", done);
      said.textContent = done ? copied : "";
      button.replaceChildren(copyIcon(done), said);
      button.title = done ? copied : label;
      button.setAttribute("aria-label", done ? copied : label);
    };
    show(false);
    // The cursor and the focus stay where they are on a click; Tab and Enter reach the button.
    button.addEventListener("mousedown", (event) => {
      event.preventDefault();
    });
    button.addEventListener("click", (event) => {
      event.preventDefault();
      const body = codeBodyAt(view.state, view.posAtDOM(button));
      if (body === null) return;
      void this.copy.copy(body).then((done) => {
        if (!done || !button.isConnected) return;
        if (timer !== null) clearTimeout(timer);
        show(true);
        timer = setTimeout(() => {
          timer = null;
          show(false);
        }, COPIED_MS);
      });
    });
    return button;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

/** Every fenced code block in view: its lines marked, its wrapper and its copy button. */
interface CodeBlocks {
  decorations: DecorationSet;
  wrappers: RangeSet<BlockWrapper>;
}

const codeLine = Decoration.line({ class: "cm-code-line" });

function codeBlocks(view: EditorView, copy: EditorCodeCopy | undefined): CodeBlocks {
  const { state } = view;
  const { doc } = state;
  const head = state.selection.main.head;
  const lines: Range<Decoration>[] = [];
  const wrappers: Range<BlockWrapper>[] = [];
  let last = -1;
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (node) => {
        if (node.name !== "FencedCode") return;
        if (node.from <= last) return false;
        last = node.from;
        const first = doc.lineAt(node.from);
        const end = doc.lineAt(node.to);
        const active = head >= first.from && head <= end.to;
        // A wrapper holds the lines that start inside it or at its end: the next line stays out.
        wrappers.push(
          BlockWrapper.create({
            tagName: "div",
            attributes: { class: active ? "cm-code-block cm-code-block-active" : "cm-code-block" },
          }).range(first.from, end.to),
        );
        for (let number = first.number; number <= end.number; number += 1) {
          lines.push(codeLine.range(doc.line(number).from));
        }
        if (copy !== undefined) {
          lines.push(
            Decoration.widget({ widget: new CopyWidget(copy), side: -1 }).range(first.from),
          );
        }
        return false;
      },
    });
  }
  return { decorations: Decoration.set(lines, true), wrappers: BlockWrapper.set(wrappers, true) };
}

function codeBlockPlugin(copy: EditorCodeCopy | undefined): Extension {
  const plugin = ViewPlugin.fromClass(
    class {
      blocks: CodeBlocks;
      constructor(view: EditorView) {
        this.blocks = codeBlocks(view, copy);
      }
      update(update: ViewUpdate) {
        if (
          update.docChanged ||
          update.selectionSet ||
          update.viewportChanged ||
          syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.blocks = codeBlocks(update.view, copy);
        }
      }
    },
    {
      decorations: (value) => value.blocks.decorations,
      provide: (self) =>
        EditorView.blockWrappers.of((view) =>
          shownFrames(view, view.plugin(self)?.blocks.wrappers ?? BlockWrapper.set([])),
        ),
    },
  );
  return [plugin, codeTheme];
}

// ---- Hidden characters (ADR 0024, hiddenChars.ts) ----------------------------------------------

// A hidden character shows as a dot in the ink of numbers in code (codeColors.ts), whose contrast
// on every note tone is tested; `&.cm-editor` outweighs CodeMirror's own red for light and dark.
const hiddenTheme = EditorView.theme({
  "&.cm-editor .cm-specialChar": { color: codeInk("number") },
});

/** A hidden character as drawn: `shown` (a dot) named `said`, as CodeMirror's own widget is. */
function hiddenDot(shown: string, said: string): HTMLElement {
  const span = document.createElement("span");
  span.className = "cm-specialChar";
  span.textContent = shown;
  span.title = said;
  // An image to assistive technology: its name is read, not the dot.
  span.setAttribute("role", "img");
  span.setAttribute("aria-label", said);
  return span;
}

/** What CodeMirror draws for a character of 32 and above. */
const HIDDEN_DOT = "\u2022";

/** A character hidden by where it stands (`contextualHiddenChars`), drawn as a dot. */
class HiddenCharWidget extends WidgetType {
  constructor(
    readonly code: number,
    readonly name: ((code: string) => string) | undefined,
  ) {
    super();
  }

  override eq(other: HiddenCharWidget): boolean {
    return other.code === this.code;
  }

  override toDOM(): HTMLElement {
    const code = codePointName(this.code);
    return hiddenDot(HIDDEN_DOT, this.name === undefined ? code : this.name(code));
  }

  override ignoreEvent(): boolean {
    return false;
  }
}

/**
 * The characters in view that are hidden by where they stand. Each line in view is read with
 * `HIDDEN_CONTEXT_UNITS` around the part in view, so every mark is judged by its true neighbours,
 * and anew on each change: CodeMirror's `MatchDecorator` reads a changed stretch alone, so a
 * selector typed before another one would leave the second unmarked.
 */
function contextualHiddenMarks(
  view: EditorView,
  name: ((code: string) => string) | undefined,
): DecorationSet {
  const { doc } = view.state;
  const marks: Range<Decoration>[] = [];
  for (const { from, to } of view.visibleRanges) {
    for (let pos = from; pos <= to;) {
      const line = doc.lineAt(pos);
      const start = Math.max(line.from, from - HIDDEN_CONTEXT_UNITS);
      const text = doc.sliceString(start, Math.min(line.to, to + HIDDEN_CONTEXT_UNITS));
      for (const offset of contextualHiddenChars(text)) {
        const at = start + offset;
        // Only the part in view: a character in the context read around it may lack a neighbour.
        if (at < from || at >= to) continue;
        const code = text.codePointAt(offset) ?? 0;
        marks.push(
          Decoration.replace({ widget: new HiddenCharWidget(code, name) }).range(
            at,
            at + (code > 0xffff ? 2 : 1),
          ),
        );
      }
      pos = line.to + 1;
    }
  }
  return Decoration.set(marks);
}

/**
 * Controls, zero width characters and direction marks show as a marked dot, in the text and in
 * code alike: what a copy carries, a terminal for example, is in sight, and no override can turn
 * the text around, since the character itself is drawn as the dot. CodeMirror's
 * `highlightSpecialChars` draws those that are hidden wherever they stand, a plugin of the same
 * look those hidden by their neighbours (tags, selectors, joiners; hiddenChars.ts).
 */
function hiddenChars(name: ((code: string) => string) | undefined): Extension {
  const contextual = ViewPlugin.fromClass(
    class {
      marks: DecorationSet;

      constructor(view: EditorView) {
        this.marks = contextualHiddenMarks(view, name);
      }

      update(update: ViewUpdate) {
        if (update.docChanged || update.viewportChanged) {
          this.marks = contextualHiddenMarks(update.view, name);
        }
      }
    },
    { decorations: (value) => value.marks },
  );
  return [
    highlightSpecialChars({
      addSpecialChars: EDITOR_EXTRA_HIDDEN,
      ...(name === undefined
        ? {}
        : {
            render: (code: number, _description: string | null, shown: string) =>
              hiddenDot(shown, name(codePointName(code))),
          }),
    }),
    contextual,
    hiddenTheme,
  ];
}

function isListLine(line: string): boolean {
  return /^\s*(?:[-*+]|\d+[.)])(?:\s|$)/.test(line);
}

/** Tab and Shift+Tab indent list items; elsewhere `false`, so Tab moves the focus on. */
function indentList(more: boolean) {
  return (view: EditorView): boolean => {
    const { state } = view;
    const lines = state.selection.ranges.flatMap((range) => {
      const first = state.doc.lineAt(range.from).number;
      const last = state.doc.lineAt(range.to).number;
      return Array.from({ length: last - first + 1 }, (_, i) => state.doc.line(first + i).text);
    });
    if (!lines.every(isListLine)) return false;
    return more ? indentMore(view) : indentLess(view);
  };
}

/** Runs a command of editorFormat.ts; a link then offers the titles that fit what was selected. */
function applyFormat(
  view: EditorView,
  format: TextCommand,
  suggest?: (typed: string) => string[],
): void {
  const change = formatChange(view.state, format);
  if (change === null) return;
  view.dispatch({ ...change, scrollIntoView: true });
  if (format !== "link" || suggest === undefined) return;
  const { state } = view;
  const { from, to } = state.selection.main;
  if (state.sliceDoc(from - 2, from) !== "[[" || state.sliceDoc(to, to + 2) !== "]]") return;
  const typed = state.sliceDoc(from, to);
  const titles = suggest(typed);
  // The title of a note is a finished link; anything else is a start to choose from.
  if (
    titles.length === 0 ||
    titles.some((title) => normalizeTitle(title) === normalizeTitle(typed))
  )
    return;
  view.dispatch({ selection: EditorSelection.cursor(to) });
  startCompletion(view);
}

/** Read only for the editor and for screen readers: CodeMirror keeps `contenteditable` either way. */
function readOnlyLock(readOnly: boolean): Extension {
  return [
    EditorState.readOnly.of(readOnly),
    EditorView.contentAttributes.of(readOnly ? { "aria-readonly": "true" } : {}),
  ];
}

/**
 * Reports the cursor's numbers to `onCursor`. The cursor and the selection are measured on every
 * call (one line and the selected text); the length of the whole text is kept per document, and
 * a long document is recounted only once typing pauses, so every keystroke stays cheap.
 */
function cursorReporter(onCursor: ((stats: CursorStats) => void) | undefined) {
  let counted: { doc: Text; length: number } | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const lengthOf = (doc: Text) => {
    const length = countLines(doc.iterLines());
    counted = { doc, length };
    return length;
  };
  /** `now`: count at once whatever the length (a new text, not a keystroke). */
  const report = (view: EditorView, now = false) => {
    if (onCursor === undefined) return;
    const { state } = view;
    const { doc } = state;
    let length = counted?.doc === doc ? counted.length : null;
    if (length === null && (now || counted === null || doc.length <= RECOUNT_AT_ONCE)) {
      length = lengthOf(doc);
    } else if (length === null) {
      // Until the pause, the last count stands; the line and column are current already.
      if (timer !== null) clearTimeout(timer);
      timer = setTimeout(() => {
        timer = null;
        report(view, true);
      }, RECOUNT_DELAY_MS);
    }
    // `from` and `to`, not `anchor` and `head`: a selection made backwards has its head first,
    // and `sliceDoc` gives nothing for a reversed range.
    const { head, from, to } = state.selection.main;
    const line = doc.lineAt(head);
    onCursor({
      line: line.number,
      column: countChars(line.text.slice(0, head - line.from)) + 1,
      selected: from === to ? 0 : countChars(state.sliceDoc(from, to)),
      length: length ?? counted?.length ?? 0,
    });
  };
  return {
    report,
    stop: () => {
      if (timer !== null) clearTimeout(timer);
      timer = null;
    },
  };
}

/** Marks a change that came from outside and is therefore not to be saved. */
const fromOutside = Annotation.define<boolean>();

/** A press beside the text, on the page around the editor, counts as one in the line next to it. */
function pressBeside(view: EditorView): () => void {
  const page = view.dom.closest<HTMLElement>(".note-page");
  const press = (event: MouseEvent) => {
    if (event.target !== page || event.button !== 0) return;
    // The title and the links keep the room beside them; from the text on it is the text's.
    if (event.clientY < view.contentDOM.getBoundingClientRect().top || view.dom.closest("[hidden]"))
      return;
    event.preventDefault();
    // The editor's own handling, with everything it can: a drag selects, Shift extends.
    view.contentDOM.dispatchEvent(new MouseEvent("mousedown", event));
  };
  page?.addEventListener("mousedown", press);
  return () => {
    page?.removeEventListener("mousedown", press);
  };
}

/** Whether `at` lies between the two halves of a surrogate pair. */
function splitsPair(text: string, at: number): boolean {
  return /[\uD800-\uDBFF]/.test(text.charAt(at - 1)) && /[\uDC00-\uDFFF]/.test(text.charAt(at));
}

/** The one range in which `next` differs from `old`, never cutting a surrogate pair. */
function changedRange(old: string, next: string) {
  if (old === next) return null;
  const most = Math.min(old.length, next.length);
  let start = 0;
  while (start < most && old[start] === next[start]) start += 1;
  if (splitsPair(old, start) || splitsPair(next, start)) start -= 1;
  let end = 0;
  while (end < most - start && old[old.length - 1 - end] === next[next.length - 1 - end]) end += 1;
  if (splitsPair(old, old.length - end) || splitsPair(next, next.length - end)) end -= 1;
  return { from: start, to: old.length - end, insert: next.slice(start, next.length - end) };
}

export function createNoteEditor(parent: HTMLElement, options: EditorOptions): NoteEditor {
  let readOnly = options.readOnly === true;
  let numbered = options.lineNumbers === true;
  const cursor = cursorReporter(options.onCursor);
  const search = noteFind();
  const lock = new Compartment();
  const numbers = new Compartment();
  const past = new Compartment();
  const allowed = styleNonce(parent.ownerDocument);
  const nonce: Extension = allowed === null ? [] : EditorView.cspNonce.of(allowed);
  /** The images of the note in this state: another note, another scope. */
  const images = (): Extension => {
    if (options.images === undefined) {
      return options.onImageRefused === undefined ? [] : imagesRefused(options.onImageRefused);
    }
    const scope = options.images.scope();
    const text = options.images.text?.bind() ?? null;
    const attached = options.files?.scope();
    return [
      shownImages(scope, options.images.words, text),
      imagePaste(scope, options.images),
      options.files === undefined || attached === undefined
        ? []
        : [fileAttach(options.files, attached, options.images)],
    ];
  };
  /** Set while a proposal of the AI is open. */
  let chatDropped: (() => void) | null = null;
  let chatLabels: ChatLabels | undefined;
  const chatWatchers = new Set<(note: { length: number; selected: boolean }) => void>();
  const chatNote = () => ({
    length: view.state.doc.length,
    selected: !view.state.selection.main.empty,
  });
  const tellChatWatchers = () => {
    for (const listener of chatWatchers) listener(chatNote());
  };
  // The preview follows the writing until the person scrolls or types for themselves.
  let chatFollows = true;
  const dropChat = () => {
    const tell = chatDropped;
    chatDropped = null;
    tell?.();
  };
  const format = (view: EditorView, wanted: TextCommand) => {
    // In the search bar, a key is not one for the text.
    if (view.state.readOnly || search.focused(view)) return;
    // Without links, brackets are plain text here: nothing to put around the words.
    if (wanted === "link" && options.links === undefined) return;
    applyFormat(view, wanted, options.links?.suggest);
    view.focus();
  };
  /** Kept beside the state, which is built anew for another note. */
  let linkConfig: LinkSuggestions | null = null;
  const state = (raw: string) => {
    const text = editorText(raw);
    const doc = Text.of(text.split("\n"));
    return EditorState.create({
      doc,
      selection: EditorSelection.cursor(text.length),
      extensions: [
        lock.of(readOnlyLock(readOnly)),
        chatPreview,
        search.extension,
        nonce,
        past.of(history()),
        // Before the Markdown language, whose Enter would come first otherwise.
        tables(),
        callouts(),
        linkSuggestionMarks(linkConfig),
        keymap.of([
          { key: "Tab", run: acceptSlash },
          ...(options.calc === undefined
            ? []
            : [{ key: "Tab", run: takeCalculation(options.calc) }]),
          { key: "Tab", run: tableTab(1), shift: tableTab(-1) },
          { key: "Tab", run: takeDateHint },
          // The notes area has no handler of its own for it (ADR 0067).
          { key: "Escape", run: hideDateHint },
          { key: "Tab", run: indentList(true), shift: indentList(false) },
          ...defaultKeymap,
          ...historyKeymap,
        ]),
        // Code in fenced blocks is colored by its language, each one loaded only once a block
        // names it (ADR 0024): the descriptions are small, the parsers come in chunks of their own.
        markdownWhileLight(doc, () =>
          markdown({ base: markdownLanguage, extensions: [codeColors] }),
        ),
        syntaxHighlighting(highlight),
        taskPlugin(options.taskLabel),
        codeBlockPlugin(options.codeCopy),
        hiddenChars(options.hiddenChar),
        options.links === undefined ? [] : linkPlugin(options.links),
        options.due === undefined ? [] : duePlugin(options.due),
        completions(options.links?.suggest, options.due, options.links !== undefined),
        options.calc === undefined ? [] : calculations(options.calc),
        options.dateHint === undefined ? [] : dateHint(options.dateHint),
        images(),
        options.sections === undefined
          ? []
          : sections(options.sections, (tr) => tr.annotation(fromOutside) === true),
        quietMarkdown({
          links: options.links !== undefined,
          image: options.images?.words.image ?? null,
        }),
        options.formatBar === undefined
          ? []
          : formatBar({ bar: options.formatBar, links: options.links !== undefined, run: format }),
        EditorView.lineWrapping,
        remeasure,
        placeholder(options.placeholder),
        numbers.of(lineNumberColumn(numbered)),
        EditorView.contentAttributes.of({
          "aria-label": options.label,
          ...(options.secret === undefined ? { spellcheck: "true" } : SECRET_ATTRIBUTES),
        }),
        options.secret === undefined ? [] : secretText(options.secret),
        theme,
        EditorView.updateListener.of((update) => {
          const outside = update.transactions.some((tr) => tr.annotation(fromOutside) === true);
          if (update.docChanged && !outside) options.onChange(update.state.doc.toString());
          if (update.docChanged || update.selectionSet) cursor.report(update.view);
          if (update.focusChanged) options.onFocus(update.view.hasFocus);
          if (update.docChanged && update.state.field(chatPreview) === null) dropChat();
          if (update.docChanged || update.selectionSet) tellChatWatchers();
        }),
      ],
    });
  };
  const view = new EditorView({ parent, state: state(options.text) });
  cursor.report(view, true);
  const unwatchPresses = pressBeside(view);
  const unwatchScrolling = watchScrolling(view, () => {
    chatFollows = false;
  });
  const own: NoteEditor = {
    focus: () => {
      view.focus();
    },
    format: (wanted) => {
      format(view, wanted);
    },
    text: () => view.state.doc.toString(),
    selectionRange: () => {
      const { from, to } = view.state.selection.main;
      return { from, to };
    },
    load: (text) => {
      dropChat();
      // The search bar goes with the note it searched. The focus is not put into the text: what is
      // typed on would land in the other note.
      view.setState(state(text));
      cursor.report(view, true);
      tellChatWatchers();
    },
    update: (text) => {
      const change = changedRange(view.state.doc.toString(), editorText(text));
      if (change === null) return;
      view.dispatch({
        changes: change,
        annotations: [fromOutside.of(true), Transaction.addToHistory.of(false)],
        effects: past.reconfigure([]),
      });
      // Taken out and put back, the history is a new one. Kept, an undo would put old words into
      // the middle of what was written elsewhere, and that would be saved.
      view.dispatch({ effects: past.reconfigure(history()) });
    },
    toggleTask: (index) => {
      const number = index + 1;
      if (number < 1 || number > view.state.doc.lines) return null;
      const line = view.state.doc.line(number);
      const offset = taskMarkOffset(line.text);
      return offset === null ? null : (flipTask(view, line.from + offset - 1)?.next ?? null);
    },
    setReadOnly: (next) => {
      if (next === readOnly) return;
      readOnly = next;
      view.dispatch({ effects: lock.reconfigure(readOnlyLock(next)) });
    },
    linksSelection: () =>
      options.links !== undefined &&
      !view.state.readOnly &&
      !view.state.selection.main.empty &&
      !search.focused(view),
    edit: (command) => {
      view.focus();
      EDIT_COMMANDS[command](view);
    },
    setLineNumbers: (on) => {
      if (on === numbered) return;
      numbered = on;
      view.dispatch({ effects: numbers.reconfigure(lineNumberColumn(on)) });
    },
    attachFile: () => {
      view.state.facet(attachFile)?.(view);
    },
    suggestLinks: (config) => {
      linkConfig = config;
      view.dispatch({ effects: setSuggestions.of(config) });
    },
    refreshLinks: () => {
      view.dispatch({ effects: linksChanged.of(null) });
    },
    revealLine: (index) => {
      const number = Math.min(Math.max(index + 1, 1), view.state.doc.lines);
      const line = view.state.doc.line(number);
      const offset = taskMarkOffset(line.text);
      // After a task's "] ", where its text starts; else the start of the line.
      const at = offset === null ? line.from : Math.min(line.to, line.from + offset + 3);
      view.dispatch({
        selection: EditorSelection.cursor(at),
        effects: [
          ...(options.sections === undefined ? [] : openAt(view.state, at)),
          EditorView.scrollIntoView(at, { y: "center" }),
        ],
      });
      view.focus();
    },
    revealHeading: (index) => {
      const at = view.state.doc.line(Math.min(Math.max(index + 1, 1), view.state.doc.lines)).from;
      view.dispatch({
        selection: EditorSelection.cursor(at),
        effects: [
          ...openAt(view.state, at),
          EditorView.scrollIntoView(at, { y: "start", yMargin: HEADING_MARGIN }),
        ],
      });
      view.focus();
    },
    foldSections: (action) => options.sections !== undefined && foldSections(view, action),
    sectionLine: (sight) => {
      const { doc, selection } = view.state;
      const { head } = selection.main;
      // While one writes, the section is the cursor's; scrolled away from it, the one on top.
      const cursorAt = view.hasFocus ? view.coordsAtPos(head) : null;
      if (cursorAt !== null && cursorAt.bottom > sight.from && cursorAt.top < sight.to) {
        return doc.lineAt(head).number - 1;
      }
      const height = sight.from + HEADING_MARGIN + 8 - view.documentTop;
      return doc.lineAt(view.lineBlockAtHeight(height).from).number - 1;
    },
    untickAll: () => {
      // A dispatch is not stopped by `readOnly`, so a read-only note keeps its ticks.
      if (view.state.readOnly) return 0;
      const offsets = untickOffsets(view.state.doc.toString());
      if (offsets.length === 0) return 0;
      view.dispatch({
        changes: offsets.map((at) => ({ from: at, to: at + 1, insert: " " })),
        userEvent: "input.untick",
        // One step of its own in the history: one undo brings every tick back, nothing else.
        annotations: isolateHistory.of("full"),
      });
      return offsets.length;
    },
    apply: (expected, next) => {
      if (view.state.readOnly || view.state.doc.toString() !== expected) return false;
      // Only what differs, so the cursor and the marks elsewhere stay where they are.
      let from = 0;
      while (from < expected.length && expected[from] === next[from]) from += 1;
      let to = expected.length;
      let end = next.length;
      while (to > from && end > from && expected[to - 1] === next[end - 1]) {
        to -= 1;
        end -= 1;
      }
      view.dispatch({
        changes: { from, to, insert: next.slice(from, end) },
        userEvent: "input.board",
        annotations: isolateHistory.of("full"),
      });
      return true;
    },
    history: (step) => {
      (step === "undo" ? undo : redo)(view);
    },
    pendingImages: () => pendingImages(view),
    dictate: (text) => {
      if (view.state.readOnly) return false;
      const { from: start, to } = view.state.selection.main;
      // Nobody sees all of what is selected: open it and write behind it (ADR 0063).
      const hidden = openHidden(view.state, { from: start, to });
      const from = hidden === null ? start : to;
      const after = view.state.sliceDoc(to, to + 2);
      // In front of a line that only its start makes a heading or a list, the words get their own.
      const ownLine =
        hidden !== null &&
        text.trim() !== "" &&
        after !== "" &&
        !after.startsWith("\n") &&
        view.state.doc.lineAt(to).from === to;
      const insert = dictationInsert(
        view.state.sliceDoc(Math.max(0, from - 2), from),
        ownLine ? "\n" : after,
        text,
      );
      view.dispatch({
        changes: { from, to, insert: ownLine ? `${insert}\n` : insert },
        selection: EditorSelection.cursor(from + insert.length),
        effects: hidden ?? [],
        userEvent: "input.dictation",
        annotations: isolateHistory.of("full"),
        scrollIntoView: true,
      });
      return true;
    },
    closeFormatBar: () =>
      (completionStatus(view.state) === "active" && closeCompletion(view)) ||
      leaveTableBar(view) ||
      closeFormatBar(view) ||
      hideDateHint(view),
    find: (action) => {
      search.run(view, action);
    },
    closeFind: () => search.close(view),
    cancelImageSize: () => cancelImageSize(view),
    chatWatch: (listener) => {
      chatWatchers.add(listener);
      listener(chatNote());
      return () => {
        chatWatchers.delete(listener);
      };
    },
    chatUnselect: () => {
      view.dispatch({ selection: { anchor: view.state.selection.main.head } });
      view.focus();
    },
    chatBegin: (dropped, labels) => {
      chatLabels = labels;
      chatFollows = true;
      if (view.state.readOnly && view.state.field(chatPreview) === null) return null;
      const base = view.state.doc.toString();
      const { from, to } = view.state.selection.main;
      chatDropped = dropped;
      view.dispatch({ effects: setChatPreview.of({ base, next: base, done: false, labels }) });
      return { text: base, selection: from < to ? [from, to] : null };
    },
    chatShow: (next, done) => {
      const open = view.state.field(chatPreview);
      if (open === null) return;
      const preview = { base: open.base, next, done, labels: chatLabels };
      // A new run begins to write over a finished proposal: follow again.
      if (open.done && !done) chatFollows = true;
      view.dispatch({ effects: setChatPreview.of(preview) });
      if (!chatFollows) return;
      // Far outside the view the mark is not drawn yet: the editor goes there first.
      const at = lastChange(view.state.doc, preview);
      if (at !== null && view.dom.querySelector(".cm-ai-caret") === null) {
        view.dispatch({ effects: EditorView.scrollIntoView(at, { y: "nearest", yMargin: 48 }) });
      }
      followCaret(view);
    },
    chatWritable: () => !readOnly,
    chatKeep: () => {
      const open = view.state.field(chatPreview);
      // The window's own lock still counts: a note that became read only keeps its text.
      if (open === null || !open.done || readOnly || view.state.doc.toString() !== open.base) {
        return false;
      }
      const change = changedRange(open.base, editorText(open.next));
      chatDropped = null;
      view.dispatch({
        effects: setChatPreview.of(null),
        ...(change === null ? {} : { changes: change }),
        annotations: isolateHistory.of("full"),
        userEvent: "input.ai",
      });
      return true;
    },
    chatEnd: () => {
      chatDropped = null;
      if (view.state.field(chatPreview) !== null) {
        view.dispatch({ effects: setChatPreview.of(null) });
      }
    },
    destroy: () => {
      dropChat();
      unwatchScrolling();
      unwatchPresses();
      cursor.stop();
      const store = options.sections?.store;
      if (store?.editor() === own) store.attach(null);
      view.destroy();
    },
  };
  options.sections?.store.attach(own);
  return own;
}
