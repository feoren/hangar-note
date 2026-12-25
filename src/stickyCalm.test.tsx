// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  FOOT_SETTLE_MS,
  footCoversNothing,
  footOpens,
  footRests,
  isCalm,
  UNSAVED_AFTER_MS,
  useStickyCalm,
  type CalmInputs,
  type FootInputs,
} from "./stickyCalm";

const resting: CalmInputs = {
  always: false,
  touched: false,
  busy: false,
  pointerInside: false,
  typing: false,
  toolFocused: false,
  windowFocused: false,
};

describe("when a sticky note is calm", () => {
  it.each<[string, Partial<CalmInputs>, boolean]>([
    ["at rest", {}, true],
    ["active, with the cursor in the text", { windowFocused: true }, true],
    ["pointed at", { pointerInside: true }, false],
    ["pointed at while typing", { pointerInside: true, typing: true }, true],
    ["the keyboard on a tool", { toolFocused: true, windowFocused: true }, false],
    ["a tool focused in a window left behind", { toolFocused: true }, true],
    ["a menu open while typing", { busy: true, typing: true }, false],
    ["used with a finger or a pen", { touched: true, typing: true }, false],
    ["no hovering pointer, or high contrast", { always: true, typing: true }, false],
  ])("%s", (_, change, calm) => {
    expect(isCalm({ ...resting, ...change })).toBe(calm);
  });
});

describe("when the bars at the foot show", () => {
  const foot: FootInputs = {
    always: false,
    touched: false,
    footFocused: false,
    windowFocused: true,
    opened: false,
  };
  it.each<[string, Partial<FootInputs>, boolean]>([
    ["nothing brought them", {}, true],
    ["the mouse brought them", { opened: true }, false],
    ["the keyboard is in them", { footFocused: true }, false],
    ["their window is left behind", { footFocused: true, windowFocused: false }, true],
    ["used with a finger or a pen", { touched: true }, false],
    ["no hovering pointer, or high contrast", { always: true }, false],
  ])("%s", (_, change, rests) => {
    expect(footRests({ ...foot, ...change })).toBe(rests);
  });

  it("covers no text of a short note, at its end, or with room of its own", () => {
    const over = { textLeft: 0, textBottom: 200, footTop: 141 };
    expect(footCoversNothing(over)).toBe(true);
    expect(footCoversNothing({ ...over, textLeft: 0.5 })).toBe(true);
    expect(footCoversNothing({ ...over, textLeft: 24 })).toBe(false);
    expect(footCoversNothing({ textLeft: 24, textBottom: 141, footTop: 141 })).toBe(true);
  });

  it("comes neither over text nor in the middle of a selection", () => {
    expect(footOpens(true, 0)).toBe(true);
    expect(footOpens(false, 0)).toBe(false);
    expect(footOpens(true, 1)).toBe(false);
  });
});

let root: Root;
let container: HTMLDivElement;
const close = vi.fn();
const bold = vi.fn();
const lockNow = vi.fn();

function Note({ busy = false, saving = false }: { busy?: boolean; saving?: boolean }) {
  const { calm, footRest, unsaved } = useStickyCalm({ busy, saving });
  return (
    <div className="note" data-calm={calm} data-foot={!footRest} data-unsaved={unsaved}>
      <header className="note-head">
        <button type="button" className="icon-button stays lock" onClick={lockNow} />
        <button type="button" className="icon-button close" onClick={close} />
      </header>
      <div className="note-tabs">
        <button type="button" className="note-tab-close" onClick={close} />
      </div>
      <div className="cm-scroller">
        <div className="cm-content" tabIndex={0} />
      </div>
      <div className="format-slot">
        <button type="button" className="bold" onClick={bold} />
      </div>
      <input className="search" />
    </div>
  );
}

function show(props: { busy?: boolean; saving?: boolean } = {}) {
  act(() => {
    root.render(<Note {...props} />);
  });
}

function part(selector: string): HTMLElement {
  const element = container.querySelector(selector);
  if (!(element instanceof HTMLElement)) throw new Error(`${selector} missing`);
  return element;
}
const calm = () => part(".note").dataset.calm === "true";
const foot = () => part(".note").dataset.foot === "true";
/** How far the text can still be scrolled; the page has no layout of its own here. */
const textLeft = (px: number) => {
  const text = part(".cm-scroller");
  Object.defineProperty(text, "scrollHeight", { configurable: true, value: 200 + px });
  Object.defineProperty(text, "clientHeight", { configurable: true, value: 200 });
  text.getBoundingClientRect = () => new DOMRect(0, 0, 320, 200);
  const slot = part(".format-slot");
  slot.getBoundingClientRect = () => new DOMRect(0, 141, 320, 59);
  Object.defineProperty(slot, "getClientRects", {
    configurable: true,
    value: () => [slot.getBoundingClientRect()],
  });
};
const unsaved = () => part(".note").dataset.unsaved === "true";

function send(target: EventTarget, event: Event) {
  act(() => {
    target.dispatchEvent(event);
  });
}
const enter = () => {
  send(document.documentElement, new MouseEvent("mouseenter"));
};
const move = (x: number, pointerType = "mouse", buttons = 0) => {
  send(
    part(".cm-content"),
    new PointerEvent("pointermove", {
      clientX: x,
      clientY: 0,
      pointerType,
      buttons,
      bubbles: true,
    }),
  );
};
const type = (selector = ".cm-content") => {
  send(part(selector), new Event("input", { bubbles: true }));
};
const key = () => {
  send(document.body, new KeyboardEvent("keydown", { key: "Tab", bubbles: true }));
};
const tap = (target: HTMLElement, pointerType: string) => {
  send(target, new PointerEvent("pointerdown", { pointerType, bubbles: true }));
  send(target, new MouseEvent("click", { bubbles: true, cancelable: true }));
};

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  close.mockClear();
  bold.mockClear();
  lockNow.mockClear();
  vi.restoreAllMocks();
  vi.useRealTimers();
});

describe("the calm of a sticky window", () => {
  it("shows the tools under the pointer and puts them away behind it", () => {
    show();
    expect(calm()).toBe(true);
    enter();
    expect(calm()).toBe(false);
    send(document.documentElement, new MouseEvent("mouseleave"));
    expect(calm()).toBe(true);
  });

  it("goes calm while typing until the mouse really moves", () => {
    show();
    enter();
    move(10);
    type();
    expect(calm()).toBe(true);
    move(11);
    expect(calm()).toBe(true);
    move(20);
    expect(calm()).toBe(false);
  });

  it("goes calm while the arrow keys move the cursor", () => {
    show();
    enter();
    send(part(".cm-content"), new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    expect(calm()).toBe(true);
  });

  it("does not take the search for the note's text", () => {
    show();
    enter();
    type(".search");
    expect(calm()).toBe(false);
  });

  it("shows the tools once the keyboard reaches one, not after a click", () => {
    show();
    key();
    act(() => {
      part(".close").focus();
    });
    expect(calm()).toBe(false);
    act(() => {
      part(".cm-content").focus();
    });
    expect(calm()).toBe(true);
    enter();
    send(part(".close"), new PointerEvent("pointerdown", { pointerType: "mouse", bubbles: true }));
    send(document.documentElement, new MouseEvent("mouseleave"));
    act(() => {
      part(".close").focus();
    });
    expect(calm()).toBe(true);
  });

  it("closes with the first click of a mouse", () => {
    show();
    enter();
    tap(part(".close"), "mouse");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it.each([".close", ".note-tab-close"])(
    "only shows the tools with a click where %s went out of sight while typing",
    (button) => {
      show();
      enter();
      move(10);
      type();
      tap(part(button), "mouse");
      expect(close).not.toHaveBeenCalled();
      expect(calm()).toBe(false);
      tap(part(button), "mouse");
      expect(close).toHaveBeenCalledTimes(1);
    },
  );

  it.each(["touch", "pen"])("lets the first tap reach what is in sight (%s)", (kind) => {
    show();
    tap(part(".lock"), kind);
    expect(lockNow).toHaveBeenCalledTimes(1);
  });

  it("takes no tap for a button that only came under the finger with it", () => {
    show();
    textLeft(40);
    // At rest the bars let every press through to the text.
    send(
      part(".cm-content"),
      new PointerEvent("pointerdown", { pointerType: "touch", bubbles: true }),
    );
    expect(foot()).toBe(true);
    send(part(".bold"), new MouseEvent("click", { bubbles: true, cancelable: true }));
    expect(bold).not.toHaveBeenCalled();
    tap(part(".bold"), "touch");
    expect(bold).toHaveBeenCalledTimes(1);
  });

  it("brings the bars at the foot by a movement, only where they cover no text", () => {
    show();
    textLeft(40);
    enter();
    move(10);
    move(20);
    expect(calm()).toBe(false);
    expect(foot()).toBe(false);
    // At the text's end: not by the scrolling itself, the mouse may rest right there.
    textLeft(0);
    send(part(".cm-scroller"), new Event("scroll"));
    expect(foot()).toBe(false);
    move(30, "mouse", 1);
    expect(foot()).toBe(false);
    move(40);
    expect(foot()).toBe(true);
    // Scrolled back, the text below them comes first.
    textLeft(40);
    send(part(".cm-scroller"), new Event("scroll"));
    expect(foot()).toBe(false);
  });

  it("takes the bars away while typing and in a window that got smaller", () => {
    show();
    textLeft(0);
    enter();
    move(10);
    move(20);
    expect(foot()).toBe(true);
    type();
    expect(foot()).toBe(false);
    // A click does not bring them, a movement does.
    tap(part(".cm-content"), "mouse");
    expect(foot()).toBe(false);
    move(30);
    expect(foot()).toBe(true);
    textLeft(12);
    send(window, new Event("resize"));
    expect(foot()).toBe(false);
  });

  it("does not take a click for a button that came under the pointer just now", () => {
    show();
    textLeft(0);
    enter();
    move(10);
    move(20);
    tap(part(".bold"), "mouse");
    expect(bold).not.toHaveBeenCalled();
    act(() => {
      vi.advanceTimersByTime(FOOT_SETTLE_MS);
    });
    tap(part(".bold"), "mouse");
    expect(bold).toHaveBeenCalledTimes(1);
  });

  it("shows the bars over text once the keyboard is in them, a click there included", () => {
    show();
    textLeft(40);
    enter();
    key();
    act(() => {
      part(".bold").focus();
    });
    expect(foot()).toBe(true);
    tap(part(".bold"), "mouse");
    expect(bold).toHaveBeenCalledTimes(1);
  });

  it.each(["touch", "pen"])("only shows the tools with the first tap (%s)", (kind) => {
    show();
    tap(part(".close"), kind);
    expect(close).not.toHaveBeenCalled();
    expect(calm()).toBe(false);
    tap(part(".close"), kind);
    expect(close).toHaveBeenCalledTimes(1);
    // They stay, also while typing, until a mouse is used.
    type();
    expect(calm()).toBe(false);
    move(5);
    expect(calm()).toBe(true);
  });

  it("keeps the tools where nothing hovers or the contrast is forced", () => {
    const real = window.matchMedia.bind(window);
    vi.spyOn(window, "matchMedia").mockImplementation((query) => {
      const list = real(query);
      Object.defineProperty(list, "matches", { value: query.includes("forced-colors") });
      return list;
    });
    show();
    type();
    expect(calm()).toBe(false);
  });

  it("speaks up when text waits for its save, never for a usual one", () => {
    show();
    type();
    show({ saving: true });
    act(() => {
      vi.advanceTimersByTime(UNSAVED_AFTER_MS - 1);
    });
    // Typing on starts the wait anew.
    type();
    act(() => {
      vi.advanceTimersByTime(UNSAVED_AFTER_MS - 1);
    });
    expect(unsaved()).toBe(false);
    act(() => {
      vi.advanceTimersByTime(2);
    });
    expect(unsaved()).toBe(true);
    show({ saving: false });
    expect(unsaved()).toBe(false);
  });
});
