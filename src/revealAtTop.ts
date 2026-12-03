// A jump to a part of a scrolling page that is still filling in: parts that load after the first
// paint (the settings' templates, earlier versions and the Hangar family) push the part away from
// where the jump put it, from above, and below a short page cannot scroll it to the top yet. So it
// is put at the top again on every frame for a moment, until the page has settled, and never
// against the person: a scroll, click, touch or key of theirs ends it at once.

/** How long the part is kept at the top; the settings' parts load within a few frames. */
export const KEEP_AT_TOP_MS = 1000;

/** What the person does that ends the keeping: they move the page or act on it themselves. */
const OWN_MOVES = ["wheel", "pointerdown", "touchstart", "keydown"] as const;

/**
 * Scrolls `element` to the top of the box it scrolls in (its `scroll-margin-top` above it) and
 * keeps it there for `ms` or until the person moves. Answers the function that ends it early,
 * e.g. when the page goes.
 */
export function revealAtTop(element: HTMLElement, ms: number = KEEP_AT_TOP_MS): () => void {
  const place = () => {
    // Instant, not smooth: a scroll animation would be restarted on every frame.
    element.scrollIntoView({ block: "start", behavior: "auto" });
  };
  let frame = 0;
  let start: number | null = null;
  let stopped = false;
  const stop = () => {
    if (stopped) return;
    stopped = true;
    cancelAnimationFrame(frame);
    for (const type of OWN_MOVES) window.removeEventListener(type, stop, true);
  };
  const tick = (time: number) => {
    start ??= time;
    if (!element.isConnected || time - start > ms) {
      stop();
      return;
    }
    place();
    frame = requestAnimationFrame(tick);
  };
  place();
  for (const type of OWN_MOVES) {
    window.addEventListener(type, stop, { capture: true, passive: true });
  }
  frame = requestAnimationFrame(tick);
  return stop;
}
