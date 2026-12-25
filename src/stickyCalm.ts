// A calm sticky note (ADR 0064): at rest only the note shows. Its header buttons come when the
// pointer moves over the note or the keyboard reaches a tool, and go again while the person types,
// since the bar over a selection and the shortcuts cover what is needed then. The bars at the foot
// lie over the text's end, so the pointer brings them only where no text is below them: what was
// readable and clickable at rest stays so under the mouse. All of it is only out of sight: its
// room, its place in the tab order and its names for a screen reader stay, so the text never
// moves. Shared by the private, the shared and the locked sticky note; the style sheet hides by
// `.note.calm` and `.note.foot-rest`.

import { useEffect, useLayoutEffect, useRef, useState } from "react";

export interface CalmInputs {
  /** The device has no pointer that hovers, or shows high contrast: the tools always stay. */
  always: boolean;
  /** The pointer used last was a finger or a pen, which cannot point without touching. */
  touched: boolean;
  /** Something of the tools is in use: a menu, a dialog, a dictation. */
  busy: boolean;
  /** The pointer is over the note's window. */
  pointerInside: boolean;
  /** Text was typed since the pointer last moved. */
  typing: boolean;
  /** The keyboard brought the focus to one of the tools. */
  toolFocused: boolean;
  /** The note's window is the active one. */
  windowFocused: boolean;
}

/** Whether the tools of the header and the tabs are out of sight now. */
export function isCalm(inputs: CalmInputs): boolean {
  if (inputs.always || inputs.touched || inputs.busy) return false;
  if (inputs.toolFocused && inputs.windowFocused) return false;
  return !inputs.pointerInside || inputs.typing;
}

export interface FootInputs {
  /** As in `CalmInputs`: these bars have room of their own then and cover nothing. */
  always: boolean;
  touched: boolean;
  /** The keyboard brought the focus into one of the bars. */
  footFocused: boolean;
  windowFocused: boolean;
  /** The mouse brought them (`footOpens`). */
  opened: boolean;
}

/** Whether the formatting bar and the status line are out of sight now. */
export function footRests(inputs: FootInputs): boolean {
  if (inputs.always || inputs.touched) return false;
  return !(inputs.footFocused && inputs.windowFocused) && !inputs.opened;
}

export interface FootGeometry {
  /** How far the text can still be scrolled down; its end keeps as much room free as the bars take. */
  textLeft: number;
  /** The lower edge of the text's window and the upper edge of the bars, in one measure. */
  textBottom: number;
  footTop: number;
}

/** No text lies under the bars: they stand below it, or its end (with their room) is in sight. */
export function footCoversNothing({ textLeft, textBottom, footTop }: FootGeometry): boolean {
  // Half pixels of a scaled screen are no text.
  return textBottom <= footTop + 1 || textLeft <= 1;
}

/**
 * Whether a movement of the mouse brings the bars: only where they cover nothing, and never while
 * a button is held, as in the middle of a selection.
 */
export function footOpens(coversNothing: boolean, buttons: number): boolean {
  return coversNothing && buttons === 0;
}

/** Less than this is a hand resting on the mouse while the other one types. */
export const POINTER_MOVE_PX = 3;

/** Text not on disk this long after the last keystroke is worth a word: a save takes half a second. */
export const UNSAVED_AFTER_MS = 2_000;

/** A click this soon after the bars came was meant for the free room they came over. */
export const FOOT_SETTLE_MS = 300;

/** The parts of the note its tools stand in. */
const FOOT = ".format-slot, .cursor-footer";
const FOOT_BOXES = ".note > .format-slot, .note > .cursor-footer";
const TOOLS = `.note-head, .note-tabs, ${FOOT}`;
/** What `.note.calm` hides in the header and the tabs (styles.css has the same list). */
const HIDDEN_AT_REST = [
  ".note-head > .icon-button:not(.on, .stays)",
  '.note-head > .drive-sign-wrap:not(:has([data-sign="problem"]))',
  ".note-tabs > .icon-button",
  ".note-tab-close",
].join(", ");
const ALWAYS_QUERIES = ["(hover: none)", "(forced-colors: active)"];

const within = (target: EventTarget | null, selector: string) =>
  target instanceof Element && target.closest(selector) !== null;
const inText = (target: EventTarget | null) => within(target, ".cm-content");

/** Where the focus is among the tools, if the keyboard brought it. */
type FocusedTool = "head" | "foot" | null;
const toolAt = (target: EventTarget | null): FocusedTool =>
  within(target, FOOT) ? "foot" : within(target, TOOLS) ? "head" : null;

/** Whether the bars would cover no text now, as the page is laid out. */
function measureFoot(): boolean {
  const text = document.querySelector(".note .cm-scroller");
  // The bar of the paper look floats above its slot.
  const bars = Array.from(document.querySelectorAll(`${FOOT_BOXES}, .format-slot > .format-bar`))
    // One that gives its room to the search or the chat has no box.
    .filter((bar) => bar.getClientRects().length > 0)
    .map((bar) => bar.getBoundingClientRect().top);
  if (text === null || bars.length === 0) return true;
  return footCoversNothing({
    textLeft: text.scrollHeight - text.clientHeight - text.scrollTop,
    textBottom: text.getBoundingClientRect().bottom,
    footTop: Math.min(...bars),
  });
}

const MOVES_CURSOR = new Set(["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End"]);

const byHand = (event: PointerEvent) =>
  event.pointerType === "touch" || event.pointerType === "pen";

export interface StickyCalm {
  /** The tools rest: the note's `calm` class. */
  calm: boolean;
  /** The bars at the foot rest: the note's `foot-rest` class. */
  footRest: boolean;
  /** The tools come and go, so the bars lie over the text's end: the note's `overlay` class. */
  overlay: boolean;
  /** The text has waited for its save longer than usual (a failed save has a notice of its own). */
  unsaved: boolean;
}

/** What the events said last. */
interface Seen {
  touched: boolean;
  pointerInside: boolean;
  typing: boolean;
  tool: FocusedTool;
  windowFocused: boolean;
  footOpened: boolean;
}
const SEEN: readonly (keyof Seen)[] = [
  "touched",
  "pointerInside",
  "typing",
  "tool",
  "windowFocused",
  "footOpened",
];

/** The calm state of this window, which is one sticky note as a whole. */
export function useStickyCalm({
  busy,
  saving,
}: {
  busy: boolean;
  /** Typed text is not on disk yet. */
  saving: boolean;
}): StickyCalm {
  const [always, setAlways] = useState(() =>
    ALWAYS_QUERIES.some((query) => window.matchMedia(query).matches),
  );
  const [seen, setSeen] = useState<Seen>(() => ({
    touched: false,
    pointerInside: false,
    typing: false,
    tool: null,
    windowFocused: document.hasFocus(),
    footOpened: false,
  }));
  const [unsaved, setUnsaved] = useState(false);
  const lastTyped = useRef(0);

  const calmWith = (now: Seen) => isCalm({ ...now, always, busy, toolFocused: now.tool !== null });
  const footRestsWith = (now: Seen) =>
    footRests({
      always,
      touched: now.touched,
      footFocused: now.tool === "foot",
      windowFocused: now.windowFocused,
      opened: now.footOpened,
    });
  // The events ask with their newest state, which may be ahead of the drawing: a click right after
  // the pointer came in must work.
  const rules = useRef({ calmWith, footRestsWith });
  useLayoutEffect(() => {
    rules.current = { calmWith, footRestsWith };
  });
  const closeCovering = useRef<() => void>(() => undefined);
  useLayoutEffect(() => {
    // A notice that went, the search that closed: the bars lie over the text again.
    closeCovering.current();
  });

  useEffect(() => {
    const queries = ALWAYS_QUERIES.map((query) => window.matchMedia(query));
    const onChange = () => {
      setAlways(queries.some((query) => query.matches));
    };
    for (const query of queries) query.addEventListener("change", onChange);
    return () => {
      for (const query of queries) query.removeEventListener("change", onChange);
    };
  }, []);

  useEffect(() => {
    let now: Seen = {
      touched: false,
      pointerInside: false,
      typing: false,
      tool: null,
      windowFocused: document.hasFocus(),
      footOpened: false,
    };
    /** Where the pointer was when it last counted as moved. */
    let at: { x: number; y: number } | null = null;
    /** The keyboard was used last, so a focus that arrives now was brought by it. */
    let keyed = false;
    /**
     * What was out of sight when the button or the finger came down: this press only brings the
     * tools, its click must not reach a button nobody saw, nor one that came under it since.
     */
    let hidden = { head: false, foot: false };
    let footSince = 0;

    // Scrolling, new text or another size never bring the bars; they only take them away again.
    const hideCovering = () => {
      if (now.footOpened && !measureFoot()) update({ footOpened: false });
    };
    closeCovering.current = hideCovering;
    const sizes = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(hideCovering);

    const update = (change: Partial<Seen>) => {
      const next = { ...now, ...change };
      if (next.typing || !next.pointerInside || next.touched) next.footOpened = false;
      if (next.footOpened !== now.footOpened) {
        sizes?.disconnect();
        if (next.footOpened) {
          footSince = Date.now();
          for (const part of document.querySelectorAll(".note .cm-scroller, .note .cm-content")) {
            sizes?.observe(part);
          }
        }
      }
      const changed = SEEN.some((key) => next[key] !== now[key]);
      now = next;
      if (changed) setSeen(next);
    };

    const onEnter = () => {
      at = null;
      update({ pointerInside: true, typing: false });
    };
    const onLeave = () => {
      update({ pointerInside: false });
    };
    const onMove = (event: PointerEvent) => {
      const touched = byHand(event);
      if (touched !== now.touched) update({ touched });
      const from = at;
      if (from === null) {
        at = { x: event.clientX, y: event.clientY };
        return;
      }
      if (Math.hypot(event.clientX - from.x, event.clientY - from.y) < POINTER_MOVE_PX) return;
      at = { x: event.clientX, y: event.clientY };
      update({
        typing: false,
        footOpened: now.footOpened || (!touched && footOpens(measureFoot(), event.buttons)),
      });
    };
    const onDown = (event: PointerEvent) => {
      const { calmWith, footRestsWith } = rules.current;
      const touched = byHand(event);
      const onFoot = within(event.target, FOOT);
      const footRest = footRestsWith(now);
      const justCame = now.footOpened && Date.now() - footSince < FOOT_SETTLE_MS;
      hidden = { head: calmWith(now), foot: footRest || justCame };
      const revealing = onFoot ? hidden.foot : hidden.head && within(event.target, HIDDEN_AT_REST);
      keyed = false;
      update({
        touched,
        // A mouse that presses here is here, whether its coming was told or not.
        pointerInside: now.pointerInside || (revealing && !touched),
        typing: false,
        tool: null,
        // Bars the keyboard brought stay under the button that is pressed now.
        footOpened: now.footOpened || (onFoot && !footRest),
      });
    };
    const onClick = (event: MouseEvent) => {
      const unseen =
        (hidden.foot && within(event.target, FOOT)) ||
        (hidden.head && within(event.target, HIDDEN_AT_REST));
      hidden = { head: false, foot: false };
      if (!unseen) return;
      event.preventDefault();
      event.stopPropagation();
    };
    const onKey = (event: KeyboardEvent) => {
      keyed = true;
      hidden = { head: false, foot: false };
      const tool = toolAt(document.activeElement);
      update({
        tool: tool ?? now.tool,
        // The cursor moves too: the person is in the text now.
        typing: now.typing || (MOVES_CURSOR.has(event.key) && inText(event.target)),
      });
    };
    const onFocusIn = (event: FocusEvent) => {
      update({ tool: keyed ? toolAt(event.target) : null });
    };
    const onInput = (event: Event) => {
      // Only the note's text: a search or a dialog has fields of its own.
      if (!inText(event.target)) return;
      lastTyped.current = Date.now();
      update({ typing: true });
    };
    const onActive = () => {
      update({ windowFocused: true });
    };
    const onInactive = () => {
      update({ windowFocused: false });
    };
    const page = document.documentElement;
    page.addEventListener("mouseenter", onEnter);
    page.addEventListener("mouseleave", onLeave);
    window.addEventListener("pointermove", onMove, true);
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("click", onClick, true);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("focusin", onFocusIn);
    window.addEventListener("input", onInput, true);
    window.addEventListener("focus", onActive);
    window.addEventListener("blur", onInactive);
    window.addEventListener("scroll", hideCovering, true);
    window.addEventListener("resize", hideCovering);
    return () => {
      closeCovering.current = () => undefined;
      sizes?.disconnect();
      page.removeEventListener("mouseenter", onEnter);
      page.removeEventListener("mouseleave", onLeave);
      window.removeEventListener("pointermove", onMove, true);
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("click", onClick, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("focusin", onFocusIn);
      window.removeEventListener("input", onInput, true);
      window.removeEventListener("focus", onActive);
      window.removeEventListener("blur", onInactive);
      window.removeEventListener("scroll", hideCovering, true);
      window.removeEventListener("resize", hideCovering);
    };
  }, []);

  useEffect(() => {
    if (!saving) return;
    const since = Date.now();
    let timer: ReturnType<typeof setTimeout>;
    const look = () => {
      const left = Math.max(since, lastTyped.current) + UNSAVED_AFTER_MS - Date.now();
      if (left <= 0) setUnsaved(true);
      else timer = setTimeout(look, left);
    };
    timer = setTimeout(look, UNSAVED_AFTER_MS);
    return () => {
      clearTimeout(timer);
      setUnsaved(false);
    };
  }, [saving]);

  return {
    calm: calmWith(seen),
    footRest: footRestsWith(seen),
    overlay: !always && !seen.touched,
    unsaved,
  };
}
