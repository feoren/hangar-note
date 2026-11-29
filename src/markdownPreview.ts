// The Markdown preview of a note, loaded only when the preview is switched on (dynamic import).
// Taken from Hangar's src/markdownPreview.ts (MIT, same owner), the notes renderer only.
//
// Security: `html: false` renders HTML in the Markdown as text. Links never become <a>, because a
// click would navigate the WebView itself away from the app: they stay highlighted, copyable text
// with the address in the tooltip. Images are not loaded but shown as their alt text; the CSP
// forbids external images anyway.
//
// Task items (`- [ ]`, `- [x]`) become real checkboxes with `data-line`, the 0-based source line,
// so a click can tick the task in the text (toggleTaskAtLine); `readOnly` disables them.
//
// Links to other notes (`[[Title]]`, ADR 0016, rules in links.ts) become a span with the title as
// escaped text and in `data-note-link`, never an <a>, an address or a path: the notes area looks
// the title up in its list of notes on a click. Code keeps them as text.

import MarkdownIt from "markdown-it";

import { lineLinks } from "./links";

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

const TASK = /^\[([ xX])\]\s+/;

function createRenderer(editableTasks: boolean) {
  const md = new MarkdownIt({ html: false, linkify: true, breaks: true });
  const escape = md.utils.escapeHtml;

  md.renderer.rules.link_open = (tokens, index) => {
    const href = String(tokens[index]?.attrGet("href") ?? "");
    return `<span class="md-link" title="${escape(href)}">`;
  };

  md.renderer.rules.link_close = () => "</span>";

  md.renderer.rules.image = (tokens, index) => {
    const token = tokens[index];
    const alt = token?.content ?? "";
    const src = String(token?.attrGet("src") ?? "");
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
      item.attrJoin("class", "task-item");
    }
    return false;
  });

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
 * Markdown as HTML for `dangerouslySetInnerHTML`; contains no links, no images, no raw HTML, only
 * the task checkboxes (disabled with `readOnlyTasks`) and the spans of links to other notes drawn
 * here.
 */
export function renderMarkdown(text: string, readOnlyTasks = false, links?: PreviewLinks): string {
  rendering = links;
  try {
    return (readOnlyTasks ? readOnly : editable).render(text);
  } finally {
    rendering = undefined;
  }
}
