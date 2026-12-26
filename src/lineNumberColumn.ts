// The column of line numbers beside the text: a surface a step darker than the note, closed by a
// line, from the top of the note to its bottom. A sticky note's editor is as high as its window, so
// the column itself is that surface. In the notes area the page scrolls as a whole and reaches
// beyond the editor (the title above, the links and the empty room below); there the page draws the
// surface (styles.css, `.note-page`), and the column only tells it how wide it is.
//
// The numbers have the size and line height of the text, so each stands on the first line of a
// wrapped paragraph.

import type { Extension } from "@codemirror/state";
import {
  EditorView,
  highlightActiveLineGutter,
  lineNumbers as lineNumberGutter,
  ViewPlugin,
} from "@codemirror/view";

/** Set on the page or the sticky note while its numbers show; its CSS reads both. */
export const NUMBERED = "data-numbered";
export const COLUMN_WIDTH = "--number-column";

/** Room for this many digits from the first line on, so the text never moves while a note grows; only
 * beyond 9999 lines the column widens. */
const DIGITS = 4;

const theme = EditorView.theme({
  ".cm-gutters": {
    border: "none",
    borderInlineEnd: "1px solid var(--number-line)",
    backgroundColor: "var(--number-surface)",
    color: "var(--note-muted)",
    userSelect: "none",
  },
  ".cm-lineNumbers .cm-gutterElement": {
    minWidth: `calc(${String(DIGITS)}ch + 18px)`,
    padding: "0 10px 0 8px",
    fontVariantNumeric: "tabular-nums",
    // The folded row of a table is a hair high: its number would lie over the next one.
    overflow: "hidden",
  },
  ".cm-activeLineGutter": { backgroundColor: "transparent" },
  "&.cm-focused .cm-activeLineGutter": { color: "var(--note-text)" },
});

/** Keeps the page's idea of the column's width right: more digits or another font change it. */
const columnWidth = ViewPlugin.define((view) => {
  const host = view.dom.closest<HTMLElement>(".note-page, .note");
  const column = view.dom.querySelector(".cm-gutters");
  if (host === null || column === null) return {};
  let shown = 0;
  const measure = () => {
    const { width } = column.getBoundingClientRect();
    // No width while the preview hides the editor: the last one stays for when it is back.
    if (width === 0 || width === shown) return;
    shown = width;
    host.style.setProperty(COLUMN_WIDTH, `${String(width)}px`);
  };
  host.setAttribute(NUMBERED, "");
  measure();
  // In the next frame, as a new width moves the text, which may not happen while sizes are told.
  let frame = 0;
  const later = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(measure);
  };
  const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(later);
  observer?.observe(column);
  return {
    destroy: () => {
      observer?.disconnect();
      cancelAnimationFrame(frame);
      host.removeAttribute(NUMBERED);
      host.style.removeProperty(COLUMN_WIDTH);
    },
  };
});

export function lineNumberColumn(on: boolean): Extension {
  return on ? [lineNumberGutter(), highlightActiveLineGutter(), columnWidth, theme] : [];
}
