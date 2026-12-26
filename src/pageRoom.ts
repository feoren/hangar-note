// The room of the open note's page (ADR 0063), for the rules of styles.css that center the text,
// let wide tables reach beside it and show the outline. A container query would do the same by
// itself, but it costs the browser about one more millisecond per keystroke in a long note; this
// runs only when the pane changes its size.

/** From here on a page has room for the outline beside its text. */
export const OUTLINE_WIDTH = 820;

/** Ref of a `.note-body`: keeps `--pane` and `data-wide` on it, and lets go when it leaves. */
export function followRoom(body: HTMLElement | null): (() => void) | undefined {
  if (body === null) return undefined;
  const measure = () => {
    // Without its scrollbar. Hidden, it has no width: the last one is the better guess.
    const width = body.clientWidth;
    if (width === 0) return;
    body.style.setProperty("--pane", `${String(width)}px`);
    body.toggleAttribute("data-wide", width >= OUTLINE_WIDTH);
  };
  measure();
  if (typeof ResizeObserver === "undefined") return undefined;
  const observer = new ResizeObserver(measure);
  observer.observe(body);
  return () => {
    observer.disconnect();
  };
}
