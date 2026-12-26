// The headings of the open note at the edge of its page (ADR 0063), one click away each, with the
// section one is in marked. It stands there only for a note long enough to get lost in
// (`outlineHelps`) and, by styles.css, where the page has room for it; everywhere else the same
// headings are in the command search. The room beside it stays the text's: a click there still sets
// the cursor.
//
// The current section follows the scrolling and the cursor outside React's render of the page: at
// most once per frame, and only a changed section renders this list again.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import type { Translate } from "./i18n";
import { entryAt, outlineHelps, type NoteSections } from "./outline";

/** Deeper headings stand no further in: the column is narrow. */
const MAX_DEPTH = 3;
/** How far below the top edge a heading still counts as the one being read. */
const READING_EDGE = 32;

/** The heading of the preview one reads, by its line; -1 above the first. */
function lineInPreview(preview: Element, top: number): number {
  let line = -1;
  for (const heading of preview.querySelectorAll<HTMLElement>("[data-line]")) {
    if (heading.getBoundingClientRect().top > top + READING_EDGE) break;
    line = Number(heading.dataset["line"]);
  }
  return line;
}

export function NoteOutline({ t, sections }: { t: Translate; sections: NoteSections }) {
  const { store } = sections;
  const outline = useSyncExternalStore(store.subscribe, store.get);
  const nav = useRef<HTMLElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [current, setCurrent] = useState(-1);
  /** The heading chosen last, for the last ones of a note, which cannot reach the top edge. */
  const chosen = useRef<number | null>(null);
  const helps = outlineHelps(outline);

  useEffect(() => {
    const scroller = nav.current?.closest<HTMLElement>(".note-body") ?? null;
    if (!helps || scroller === null) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      // Not shown in a narrow page: nothing to follow.
      if (nav.current === null || nav.current.offsetParent === null) return;
      const { top, bottom } = scroller.getBoundingClientRect();
      const atEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 2;
      if (!atEnd) chosen.current = null;
      const preview = scroller.querySelector(".note-preview");
      const line =
        preview === null
          ? (store.editor()?.sectionLine({ from: top, to: bottom }) ?? -1)
          : (chosen.current ?? lineInPreview(preview, top));
      setCurrent(entryAt(store.get().entries, line));
    };
    const follow = () => {
      if (frame === 0) frame = requestAnimationFrame(measure);
    };
    follow();
    scroller.addEventListener("scroll", follow, { passive: true });
    // Other room may also bring the outline into sight.
    const room = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(follow);
    room?.observe(scroller);
    const leave = [store.onMoved(follow), store.subscribe(follow)];
    return () => {
      cancelAnimationFrame(frame);
      scroller.removeEventListener("scroll", follow);
      room?.disconnect();
      for (const stop of leave) stop();
    };
  }, [helps, store]);

  // A long outline scrolls along, but only itself: `scrollIntoView` would move the note as well.
  useEffect(() => {
    const [frame, item] = [box.current, box.current?.querySelector<HTMLElement>("[aria-current]")];
    if (frame == null || item == null) return;
    const [outer, inner] = [frame.getBoundingClientRect(), item.getBoundingClientRect()];
    if (inner.top < outer.top) frame.scrollTop -= outer.top - inner.top + inner.height;
    else if (inner.bottom > outer.bottom) {
      frame.scrollTop += inner.bottom - outer.bottom + inner.height;
    }
  }, [current]);

  if (!helps) return null;
  const { entries } = outline;
  const reachable = Math.min(Math.max(current, 0), entries.length - 1);

  // One stop for Tab, the arrows go on from it, as in the lists beside the note.
  const onKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    const buttons = [...event.currentTarget.querySelectorAll("button")];
    const at = buttons.findIndex((button) => button === event.target);
    const next = {
      ArrowUp: Math.max(at - 1, 0),
      ArrowDown: Math.min(at + 1, buttons.length - 1),
      Home: 0,
      End: buttons.length - 1,
    }[event.key];
    if (at < 0 || next === undefined || event.ctrlKey || event.metaKey || event.altKey) return;
    event.preventDefault();
    buttons[next]?.focus();
  };

  return (
    <nav ref={nav} className="note-outline" aria-label={t("outline.title")} onKeyDown={onKeyDown}>
      <div ref={box} className="note-outline-box">
        <ul>
          {entries.map(({ line, depth, text }, index) => (
            <li key={line}>
              <button
                type="button"
                data-depth={Math.min(depth, MAX_DEPTH)}
                tabIndex={index === reachable ? 0 : -1}
                aria-current={index === current ? "location" : undefined}
                onClick={() => {
                  chosen.current = line;
                  sections.jump(line);
                }}
              >
                <span>{text}</span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </nav>
  );
}
