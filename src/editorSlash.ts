// The "/" menu of the editor (ADR 0060): the same list as after `[[` and `@`, fed by one more
// source. Every entry only writes into the note, so it works wherever the note can be written,
// locked ones included. A choice is one step of undo and takes the typed "/" with it.

import {
  acceptCompletion,
  currentCompletions,
  startCompletion,
  type Completion,
  type CompletionContext,
  type CompletionSource,
} from "@codemirror/autocomplete";
import { isolateHistory } from "@codemirror/commands";
import { ensureSyntaxTree, language, syntaxTree } from "@codemirror/language";
import { EditorSelection, type EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

import { blockText } from "./blockInsert";
import { CALLOUT_ICONS } from "./calloutIcons";
import { INSERTABLE_CALLOUTS, type InsertableCallout } from "./callouts";
import { calloutInsertion, calloutsIn } from "./editorCallouts";
import { attachFile } from "./editorFiles";
import { inCode } from "./editorMarks";
import { tableInsertion } from "./editorTables";
import {
  createTranslator,
  detectLanguage,
  loadDictionary,
  type MessageKey,
  type Translate,
} from "./i18n";
import { lineIcon, type IconShape } from "./lineIcon";
import { typedLink } from "./links";
import { textStart } from "./noteText";
import { slashLine, slashRank, slashTrigger, type LineEntry } from "./slashMenu";
import { localDay, localTime } from "./templates";

export type SlashEntry =
  LineEntry | InsertableCallout | "table" | "code" | "rule" | "date" | "time" | "link" | "file";

/** Drawn as in icons.tsx and the format bar. */
const ICONS: Readonly<Record<SlashEntry, readonly IconShape[]>> = {
  task: [
    ["rect", { x: "2", y: "2.5", width: "4", height: "4", rx: "1" }],
    ["path", { d: "M2.8 11.6l1.2 1.2 2.2-2.6M8.5 4.5h5M8.5 11.5h5" }],
  ],
  bullet: [
    ["circle", { cx: "3", cy: "4.5", r: "0.7", fill: "currentColor" }],
    ["circle", { cx: "3", cy: "11.5", r: "0.7", fill: "currentColor" }],
    ["path", { d: "M6 4.5h7.5M6 11.5h7.5" }],
  ],
  numbered: [
    [
      "path",
      { d: "M2.5 3l1-.8v4.3M2 9.8c.3-.9 2.2-.9 2.2.2S2 12.5 2 13h2.4M7 4.5h6.5M7 11.5h6.5" },
    ],
  ],
  heading: [["path", { d: "M4 3v10M12 3v10M4 8h8" }]],
  table: [["path", { d: "M2 3h12v10H2zM2 6.5h12M6 6.5V13M10 6.5V13" }]],
  tip: CALLOUT_ICONS.tip,
  important: CALLOUT_ICONS.important,
  warning: CALLOUT_ICONS.warning,
  code: [["path", { d: "M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5" }]],
  quote: [["path", { d: "M3 3v10M6.5 5.5h7M6.5 8h7M6.5 10.5h4.5" }]],
  rule: [["path", { d: "M2 8h12M5 4h6M5 12h6" }]],
  date: [["path", { d: "M2.5 4h11v9.5h-11zM2.5 7h11M5.5 2.5v3M10.5 2.5v3" }]],
  time: [
    ["circle", { cx: "8", cy: "8", r: "6" }],
    ["path", { d: "M8 4.8V8l2.2 1.4" }],
  ],
  file: [
    [
      "path",
      {
        d: "M13 7.5l-5.2 5.2a3 3 0 0 1-4.3-4.3l5.7-5.7a2 2 0 0 1 2.9 2.9L6.5 11.2a1 1 0 0 1-1.4-1.4l5-5",
      },
    ],
  ],
  link: [
    ["path", { d: "M6.8 9.2a2.6 2.6 0 0 0 3.7 0l2.2-2.2a2.6 2.6 0 0 0-3.7-3.7l-.9.9" }],
    ["path", { d: "M9.2 6.8a2.6 2.6 0 0 0-3.7 0L3.3 9a2.6 2.6 0 0 0 3.7 3.7l.9-.9" }],
  ],
};

/** The entry each offered completion stands for. */
const offered = new WeakMap<Completion, SlashEntry>();

/** The icon before an entry of this list, nothing before those of the other lists. */
export function slashIcon(completion: Completion): Node | null {
  const entry = offered.get(completion);
  if (entry === undefined) return null;
  const icon = lineIcon(ICONS[entry], 16);
  icon.classList.add("cm-slash-icon");
  return icon;
}

interface Entry {
  id: SlashEntry;
  name: MessageKey;
  words: MessageKey;
  /** The value it writes, shown at the right. */
  value?: (now: Date) => string;
  /** Fits into a table's cell. */
  inline?: true;
}

const ENTRIES: readonly Entry[] = [
  { id: "task", name: "slash.task", words: "slash.find.task" },
  { id: "bullet", name: "slash.bullet", words: "slash.find.bullet" },
  { id: "numbered", name: "slash.numbered", words: "slash.find.numbered" },
  { id: "heading", name: "slash.heading", words: "slash.find.heading" },
  { id: "table", name: "slash.table", words: "slash.find.table" },
  { id: "code", name: "slash.code", words: "slash.find.code" },
  { id: "quote", name: "slash.quote", words: "slash.find.quote" },
  { id: "rule", name: "slash.rule", words: "slash.find.rule" },
  ...INSERTABLE_CALLOUTS.map((id) => ({
    id,
    name: `callout.${id}` as const,
    words: "slash.find.callout" as const,
  })),
  { id: "date", name: "slash.date", words: "slash.find.date", value: localDay, inline: true },
  { id: "time", name: "slash.time", words: "slash.find.time", value: localTime, inline: true },
  { id: "link", name: "slash.link", words: "slash.find.link", inline: true },
  { id: "file", name: "slash.file", words: "slash.find.file", inline: true },
];

/** Where nothing typed is a command: addresses, link targets and HTML. */
const PLAIN_NODES = new Set(["Link", "Image", "URL", "Autolink", "HTMLTag", "HTMLBlock"]);

function around(state: EditorState, pos: number): { plain: boolean; table: boolean } {
  let node: ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]> | null = syntaxTree(
    state,
  ).resolveInner(pos, 1);
  let plain = false;
  let table = false;
  for (; node !== null; node = node.parent) {
    if (PLAIN_NODES.has(node.name)) plain = true;
    if (node.name === "Table") table = true;
  }
  return { plain, table };
}

/** Whether `pos` lies in an address, a link target or HTML. */
export function plainPlace(state: EditorState, pos: number): boolean {
  return around(state, pos).plain;
}

/** Writes the entry over the typed word, `from` (the "/") to `to`. */
function insert(view: EditorView, entry: SlashEntry, from: number, to: number): void {
  const { state } = view;
  const line = state.doc.lineAt(to);
  const before = line.text.slice(0, from - line.from);
  const after = line.text.slice(to - line.from);
  const done = (spec: Parameters<EditorView["dispatch"]>[0]) => {
    view.dispatch(spec, {
      annotations: isolateHistory.of("full"),
      scrollIntoView: true,
    });
  };
  if (entry === "table") {
    view.dispatch(tableInsertion(state, from, to));
    return;
  }
  if (entry === "tip" || entry === "important" || entry === "warning") {
    done({
      ...calloutInsertion(state, entry, from, to, { from, to }),
      userEvent: "input.complete",
    });
    return;
  }
  if (entry === "file") {
    done({ changes: { from, to }, selection: EditorSelection.cursor(from) });
    view.state.facet(attachFile)?.(view);
    return;
  }
  if (entry === "date" || entry === "time" || entry === "link") {
    const now = new Date();
    const text = entry === "link" ? "[[]]" : (entry === "date" ? localDay : localTime)(now);
    done({
      changes: { from, to, insert: text },
      selection: EditorSelection.cursor(from + (entry === "link" ? 2 : text.length)),
      userEvent: "input.complete",
    });
    // The titles offered after `[[`, where the window knows them.
    if (entry === "link") startCompletion(view);
    return;
  }
  if (entry === "code" || entry === "rule") {
    const block = blockText(
      {
        line: before + after,
        above: line.number > 1 ? state.doc.line(line.number - 1).text : null,
        below: line.number < state.doc.lines ? state.doc.line(line.number + 1).text : null,
      },
      entry === "code" ? "```\n\n```" : "---",
      entry === "rule",
    );
    // Into the fence, or onto the line below the divider.
    const cursor = line.from + block.at + 4;
    done({
      changes: { from: line.from, to: line.to, insert: block.insert },
      selection: EditorSelection.cursor(cursor),
      userEvent: "input.complete",
    });
    return;
  }
  // The blank before the "/" goes with it, unless it belongs to the line's own mark.
  const kept = after === "" && textStart(before) < before.length ? before.trimEnd() : before;
  const text = slashLine(kept + after, entry);
  done({
    changes: { from: line.from, to: line.to, insert: text },
    selection: EditorSelection.cursor(line.from + Math.max(0, text.length - after.length)),
    userEvent: "input.complete",
  });
}

export interface SlashOptions {
  /** `[[Title]]` is a link here. */
  links: boolean;
}

export function slashSource({ links }: SlashOptions): CompletionSource {
  // The search words of German and English count in every language; English is always loaded.
  void loadDictionary("de").catch(() => null);
  return (context: CompletionContext) => {
    const { state, pos } = context;
    // Without the Markdown language (editorPlain.ts) code cannot be told from text.
    if (state.readOnly || context.view?.composing === true || state.facet(language) === null) {
      return null;
    }
    const line = state.doc.lineAt(pos);
    const before = state.sliceDoc(line.from, pos);
    const found = slashTrigger(before);
    if (found === null || typedLink(before) !== null) return null;
    const at = line.from + found.at;
    if (ensureSyntaxTree(state, pos, 50) === null || inCode(state, at)) return null;
    const { plain, table } = around(state, at);
    if (plain) return null;
    const lang = detectLanguage(context.view?.dom.ownerDocument.documentElement.lang ?? "");
    const t = createTranslator(lang);
    const others: Translate[] = [createTranslator("de"), createTranslator("en")];
    const now = new Date();
    const attaches = state.facet(attachFile) !== null;
    const boxed = calloutsIn(state, line.from, line.to).length > 0;
    const options = ENTRIES.filter(
      (entry) =>
        (entry.id !== "link" || links) &&
        (entry.id !== "file" || attaches) &&
        (!table || entry.inline === true) &&
        (!boxed || !INSERTABLE_CALLOUTS.some((kind) => kind === entry.id)),
    )
      .map((entry, order) => {
        const words = [t, ...others].flatMap((each) => [each(entry.name), each(entry.words)]);
        return { entry, order, rank: slashRank(found.query, t(entry.name), words) };
      })
      .flatMap(({ entry, order, rank }) => (rank === null ? [] : [{ entry, order, rank }]))
      .sort((a, b) => a.rank - b.rank || a.order - b.order)
      .map(({ entry }): Completion => {
        const completion: Completion = {
          label: t(entry.name),
          ...(entry.value === undefined ? {} : { detail: entry.value(now) }),
          type: "slash",
          // `from` moves with changes from outside while the list is open; `at` does not.
          apply: (view: EditorView, _completion: unknown, from: number, to: number) => {
            if (view.state.sliceDoc(from - 1, from) === "/") insert(view, entry.id, from - 1, to);
          },
        };
        offered.set(completion, entry.id);
        return completion;
      });
    if (options.length === 0) return null;
    return { from: at + 1, to: pos, filter: false, options };
  };
}

/**
 * Tab takes the chosen entry of the "/" menu or of the snippets (ADR 0072); other lists leave Tab
 * as it was.
 */
export function acceptSlash(view: EditorView): boolean {
  const type = currentCompletions(view.state)[0]?.type;
  return (type === "slash" || type === "snippet-text") && acceptCompletion(view);
}
