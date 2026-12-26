// The Markdown preview of a note, loaded only when the preview is switched on (dynamic import).
// Taken from Hangar's src/markdownPreview.ts (MIT, same owner), the notes renderer only.
//
// Security: `html: false` renders HTML in the Markdown as text. Links never become <a>, because a
// click would navigate the WebView itself away from the app: they stay highlighted, copyable text
// with the address in the tooltip. Images are not loaded but shown as their alt text; the CSP
// forbids external images anyway. Only an image of the note itself (`assets/<sha256>.<ext>`, ADR
// 0038, noteImages.ts) becomes a slot the window fills from the backend (noteImageView.ts); without
// that it stays its alt text as well.
//
// Task items (`- [ ]`, `- [x]`) become real checkboxes with `data-line`, the 0-based source line,
// so a click can tick the task in the text (toggleTaskAtLine); `readOnly` disables them.
//
// Links to other notes (`[[Title]]`, ADR 0016, rules in links.ts) become a span with the title as
// escaped text and in `data-note-link`, never an <a>, an address or a path: the notes area looks
// the title up in its list of notes on a click. Code keeps them as text.
//
// A due date in a task line (`@2026-12-24` or the Obsidian form, ADR 0036, rules in dueDates.ts)
// becomes a badge span with the day in words when the caller names the formatter; the source text
// is its tooltip. Only the first line of a task counts, as in the list of open tasks.
//
// A fenced code block gets a copy button (ADR 0024) when the caller names it: a plain button
// with a fixed icon and the escaped label; the window copies the block's text on a click. Hidden
// characters in code, fenced, indented or inline (controls, zero width, direction marks, tags;
// hiddenChars.ts), show as a marked dot around the character itself, so the copy stays exact and
// what is seen is what is copied; the mark isolates its direction, so an override cannot turn
// the code around.

import MarkdownIt, { type StateCore, type Token } from "markdown-it";

import { calloutSvg } from "./calloutIcons";
import { calloutKind } from "./callouts";

import { lineDue, parseRule, ruleWord, type Rule } from "./dueDates";
import { markHiddenChars } from "./hiddenChars";
import { createTranslator, detectLanguage } from "./i18n";
import { lineLinks } from "./links";
import { FILE_SLOT } from "./fileCardView";
import { splitWidth } from "./imageWidth";
import { fileLinks, fileNameOf, isFilePath } from "./noteFiles";
import { isImagePath } from "./noteImages";
import { IMAGE_SLOT, IMAGE_SLOT_ALT, IMAGE_SLOT_WIDTH } from "./noteImageView";

/** What the preview needs to mark links whose note is missing. */
export interface PreviewLinks {
  /** Whether a note of that title exists; `null` where the window cannot know. */
  exists: (title: string) => boolean | null;
  /** A link's tooltip. */
  hint: (title: string, exists: boolean | null) => string;
}

/**
 * The links of the render in progress. Rendering is synchronous, so this holds for exactly one
 * `renderMarkdown` call; markdown-it's own `env` is an untyped record.
 */
let rendering: PreviewLinks | undefined;
/** The copy button's label for the render in progress; without one, code blocks have none. */
let copyLabel: string | undefined;
/** The tooltip of a hidden character in code for the render in progress (`U+202E` without). */
let hiddenName: ((code: string) => string) | undefined;
/** A due date (with its time) and a repeat word in words; without them a badge shows the source. */
let dueWords: ((iso: string, time: string | null) => string) | undefined;
let repeatWords: ((rule: Rule) => string) | undefined;

/** The copy icon of the code blocks' button: fixed markup, no data in it. */
const COPY_ICON =
  '<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2"/></svg>';

const TASK = /^\[([ xX])\]\s+/;

/**
 * Splits the text token that holds the task's counting date into text, a badge and text. The date
 * is found on the task's first line as the list does (`lineDue`), then looked for from the end in
 * the first line's text tokens, so a copy of it earlier in the line (a date that does not count)
 * stays text.
 */
function badgeDue(NewToken: StateCore["Token"], inline: Token): void {
  const children = inline.children;
  if (children === null) return;
  const firstLine = inline.content.split("\n", 1)[0] ?? "";
  const line = `- ${firstLine}`;
  const mark = lineDue(line);
  if (mark === null) return;
  let end = children.findIndex((child) => child.type === "softbreak" || child.type === "hardbreak");
  if (end < 0) end = children.length;
  /** Puts a badge in place of `source` in the last text token of the first line that holds it. */
  const badgeFor = (source: string, meta: Record<string, unknown>) => {
    for (let index = end - 1; index >= 0; index -= 1) {
      const child = children[index];
      if (child?.type !== "text") continue;
      const at = child.content.lastIndexOf(source);
      if (at < 0) continue;
      const parts: Token[] = [];
      const text = (content: string) => {
        if (content === "") return;
        const token = new NewToken("text", "", 0);
        token.content = content;
        parts.push(token);
      };
      text(child.content.slice(0, at));
      const badge = new NewToken("due_badge", "span", 0);
      badge.meta = { ...meta, source };
      parts.push(badge);
      text(child.content.slice(at + source.length));
      children.splice(index, 1, ...parts);
      end += parts.length - 1;
      return;
    }
  };
  badgeFor(line.slice(mark.from, mark.to), { date: mark.date, time: mark.time });
  if (mark.repeat !== null) {
    badgeFor(line.slice(mark.repeat.from, mark.repeat.to), {
      rule: ruleWord(mark.repeat).slice(1),
    });
  }
}

/** An address with its name decoded: markdown-it encodes what the source writes as it is. */
function fileNameKey(path: string): string {
  return `${path.slice(0, path.lastIndexOf("/"))}/${fileNameOf(path) ?? ""}`;
}

function createRenderer(editableTasks: boolean) {
  const md = new MarkdownIt({ html: false, linkify: true, breaks: true });
  const escape = md.utils.escapeHtml;

  md.renderer.rules.link_open = (tokens, index) => {
    const href = String(tokens[index]?.attrGet("href") ?? "");
    return `<span class="md-link" title="${escape(href)}">`;
  };

  md.renderer.rules.link_close = () => "</span>";

  // The outline finds a heading by its line (ADR 0063).
  md.renderer.rules.heading_open = (tokens, index, options, _env, self) => {
    const token = tokens[index];
    if (token?.map != null) token.attrSet("data-line", String(token.map[0]));
    return self.renderToken(tokens, index, options);
  };

  // A wide table scrolls in its own box. The column's alignment is a class: markdown-it's `style`
  // attribute is one the content security policy refuses.
  md.renderer.rules.table_open = () => `<div class="md-table"><table>\n`;
  md.renderer.rules.table_close = () => "</table></div>\n";
  const cell: NonNullable<typeof md.renderer.rules.th_open> = (
    tokens,
    index,
    options,
    _env,
    self,
  ) => {
    const token = tokens[index];
    const align = /text-align:(center|right)/.exec(String(token?.attrGet("style") ?? ""))?.[1];
    if (token?.attrs) token.attrs = token.attrs.filter(([name]) => name !== "style");
    if (align !== undefined) token?.attrJoin("class", `md-align-${align}`);
    return self.renderToken(tokens, index, options);
  };
  md.renderer.rules.th_open = cell;
  md.renderer.rules.td_open = cell;

  /** Rendered code with its hidden characters as marked dots (hiddenChars.ts). */
  const marked = (html: string) =>
    markHiddenChars(html, (code) => escape(hiddenName === undefined ? code : hiddenName(code)));

  // Inline code is marked as a code block is: it is copied into terminals just as often, and an
  // override inside it would turn the code around. Prose stays as it is, since the direction
  // marks belong in ordinary Arabic and Hebrew text.
  const codeInline = md.renderer.rules.code_inline;
  md.renderer.rules.code_inline = (tokens, index, options, env, self) =>
    marked(codeInline ? codeInline(tokens, index, options, env, self) : "");
  // An indented code block is code as a fenced one is, only without a copy button.
  const codeBlock = md.renderer.rules.code_block;
  md.renderer.rules.code_block = (tokens, index, options, env, self) =>
    marked(codeBlock ? codeBlock(tokens, index, options, env, self) : "");

  const fence = md.renderer.rules.fence;
  md.renderer.rules.fence = (tokens, index, options, env, self) => {
    // Hidden characters show as marked dots: the copy button copies them too.
    const block = marked(fence ? fence(tokens, index, options, env, self) : "");
    if (copyLabel === undefined) return block;
    const label = escape(copyLabel);
    return `<div class="md-code"><button type="button" class="md-code-copy" title="${label}" aria-label="${label}">${COPY_ICON}<span></span></button>${block}</div>\n`;
  };

  md.renderer.rules.image = (tokens, index) => {
    const token = tokens[index];
    const alt = token?.content ?? "";
    const src = String(token?.attrGet("src") ?? "");
    if (isImagePath(src)) {
      const { name, width } = splitWidth(alt);
      const size = width === null ? "" : ` ${IMAGE_SLOT_WIDTH}="${String(width)}"`;
      return `<span class="note-image" ${IMAGE_SLOT}="${src}" ${IMAGE_SLOT_ALT}="${escape(name)}"${size}>[${escape(name)}]</span>`;
    }
    return `<span class="md-image" title="${escape(src)}">[${escape(alt)}]</span>`;
  };

  // After inline parsing: an item whose paragraph starts with "[ ] " gets a checkbox token instead.
  md.core.ruler.after("inline", "task_items", (state) => {
    const tokens = state.tokens;
    for (let index = 2; index < tokens.length; index += 1) {
      const inline = tokens[index];
      const paragraph = tokens[index - 1];
      const item = tokens[index - 2];
      if (inline?.type !== "inline" || paragraph?.type !== "paragraph_open") continue;
      if (item?.type !== "list_item_open") continue;
      const first = inline.children?.[0];
      const match = first?.type === "text" ? TASK.exec(first.content) : null;
      const line = paragraph.map?.[0];
      if (!first || !match || line === undefined) continue;
      first.content = first.content.slice(match[0].length);
      const box = new state.Token("task_box", "input", 0);
      box.meta = { checked: match[1] !== " ", line };
      inline.children?.unshift(box);
      badgeDue(state.Token, inline);
      item.attrJoin("class", "task-item");
    }
    return false;
  });

  // A quote of the top level that starts with `[!TIP]` alone is a box (ADR 0078): the mark goes,
  // a symbol and a word take its place.
  md.core.ruler.push("callouts", (state) => {
    const tokens = state.tokens;
    for (let index = 0; index + 2 < tokens.length; index += 1) {
      const open = tokens[index];
      const inline = tokens[index + 2];
      if (open?.type !== "blockquote_open" || open.level !== 0) continue;
      if (tokens[index + 1]?.type !== "paragraph_open" || inline?.type !== "inline") continue;
      const children = inline.children ?? [];
      let end = children.findIndex(
        (child) => child.type === "softbreak" || child.type === "hardbreak",
      );
      if (end < 0) end = children.length;
      const kind = calloutKind(inline.content.split("\n", 1)[0] ?? "");
      if (kind === null) continue;
      open.attrJoin("class", `md-callout md-callout-${kind}`);
      const title = new state.Token("callout_title", "p", 0);
      title.meta = { kind };
      title.block = true;
      children.splice(0, end + 1);
      tokens.splice(index + 1, 0, title);
      index += 1;
      // The paragraph held the mark alone: it goes whole.
      if (children.length === 0) tokens.splice(index + 1, 3);
    }
    return false;
  });

  md.renderer.rules["callout_title"] = (tokens, index) => {
    const meta: unknown = tokens[index]?.meta;
    const kind = calloutKind(
      typeof meta === "object" && meta !== null && "kind" in meta ? `[!${String(meta.kind)}]` : "",
    );
    if (kind === null) return "";
    const lang = typeof document === "undefined" ? "" : document.documentElement.lang;
    const word = createTranslator(detectLanguage(lang))(`callout.${kind}`);
    return `<p class="md-callout-title">${calloutSvg(kind)}<span>${escape(word)}</span></p>\n`;
  };

  // Last, once the text is joined: a text token holding `[[Title]]` is split into text and links.
  md.core.ruler.push("note_links", (state) => {
    for (const block of state.tokens) {
      if (block.type !== "inline" || !block.children) continue;
      const children: typeof block.children = [];
      for (const child of block.children) {
        const found = child.type === "text" ? lineLinks(child.content) : [];
        if (found.length === 0) {
          children.push(child);
          continue;
        }
        let last = 0;
        const text = (content: string) => {
          if (content === "") return;
          const token = new state.Token("text", "", 0);
          token.content = content;
          children.push(token);
        };
        for (const link of found) {
          text(child.content.slice(last, link.from - 2));
          const token = new state.Token("note_link", "span", 0);
          token.meta = { target: link.target };
          children.push(token);
          last = link.to + 2;
        }
        text(child.content.slice(last));
      }
      block.children = children;
    }
    return false;
  });

  // A link to an attached file (ADR 0065) becomes an empty slot holding its name; `fillFiles`
  // draws the card. The link's own words are dropped: they cannot disguise the file.
  md.core.ruler.push("note_files", (state) => {
    for (const block of state.tokens) {
      if (block.type !== "inline" || !block.children) continue;
      const children: typeof block.children = [];
      let inside = false;
      // Only an address that stands literally in the source, as the editor and the lock see it.
      const written = new Set(fileLinks(block.content).map((link) => fileNameKey(link.path)));
      for (const child of block.children) {
        const href = child.type === "link_open" ? String(child.attrGet("href") ?? "") : "";
        if (isFilePath(href) && written.has(fileNameKey(href))) {
          const token = new state.Token("note_file", "span", 0);
          token.meta = { path: href };
          children.push(token);
          inside = true;
        } else if (inside) {
          if (child.type === "link_close") inside = false;
        } else {
          children.push(child);
        }
      }
      block.children = children;
    }
    return false;
  });

  md.renderer.rules["note_file"] = (tokens, index) => {
    const meta: unknown = tokens[index]?.meta;
    const path =
      typeof meta === "object" && meta !== null && "path" in meta && typeof meta.path === "string"
        ? meta.path
        : "";
    return `<span class="note-file" ${FILE_SLOT}="${escape(path)}">${escape(fileNameOf(path) ?? "")}</span>`;
  };

  md.renderer.rules["note_link"] = (tokens, index) => {
    const meta: unknown = tokens[index]?.meta;
    const target =
      typeof meta === "object" &&
      meta !== null &&
      "target" in meta &&
      typeof meta.target === "string"
        ? meta.target
        : "";
    const exists = rendering?.exists(target) ?? null;
    const hint = rendering?.hint(target, exists) ?? target;
    const missing = exists === false ? " md-note-link-missing" : "";
    return `<span class="md-note-link${missing}" role="link" tabindex="0" data-note-link="${escape(target)}" title="${escape(hint)}">${escape(target)}</span>`;
  };

  md.renderer.rules["due_badge"] = (tokens, index) => {
    const meta = tokens[index]?.meta;
    const text = (name: string) => (typeof meta?.[name] === "string" ? meta[name] : null);
    const source = text("source") ?? "";
    const rule = parseRule(text("rule") ?? "");
    if (rule !== null) {
      const words = repeatWords?.(rule) ?? source;
      return `<span class="md-due" title="${escape(source)}">${escape(words)}</span>`;
    }
    const date = text("date") ?? "";
    const words = dueWords?.(date, text("time")) ?? source;
    return `<span class="md-due" data-due="${escape(date)}" title="${escape(source)}">${escape(words)}</span>`;
  };

  md.renderer.rules["task_box"] = (tokens, index) => {
    const meta = tokens[index]?.meta;
    const checked = meta?.["checked"] === true;
    const line = typeof meta?.["line"] === "number" ? meta["line"] : -1;
    const disabled = editableTasks ? "" : " disabled";
    return `<input type="checkbox" class="md-task" data-line="${String(line)}"${checked ? " checked" : ""}${disabled}> `;
  };

  return md;
}

const editable = createRenderer(true);
const readOnly = createRenderer(false);

/**
 * Markdown as HTML for `dangerouslySetInnerHTML`; contains no links, no images (only empty slots
 * for the note's own ones, filled by `fillImages`), no raw HTML, only the task checkboxes (disabled with `readOnlyTasks`), the spans of links to other notes, the
 * marked hidden characters in code (their tooltip from `hiddenChar`, given the code point
 * as `U+202E`) and, with `copyCode` (the button's label), a copy button on each fenced code block,
 * drawn here; a due date of a task is a badge span, its words from `dueText`.
 */
export function renderMarkdown(
  text: string,
  readOnlyTasks = false,
  links?: PreviewLinks,
  copyCode?: string,
  hiddenChar?: (code: string) => string,
  dueText?: (iso: string, time: string | null) => string,
  repeatText?: (rule: Rule) => string,
): string {
  rendering = links;
  copyLabel = copyCode;
  hiddenName = hiddenChar;
  dueWords = dueText;
  repeatWords = repeatText;
  try {
    return (readOnlyTasks ? readOnly : editable).render(text);
  } finally {
    rendering = undefined;
    copyLabel = undefined;
    hiddenName = undefined;
    dueWords = undefined;
    repeatWords = undefined;
  }
}
