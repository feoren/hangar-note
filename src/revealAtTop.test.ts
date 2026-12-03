// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { KEEP_AT_TOP_MS, revealAtTop } from "./revealAtTop";

/** A part of a page, its scrolls counted. */
function part() {
  const element = document.createElement("section");
  document.body.append(element);
  const scroll = vi.fn<(options?: ScrollIntoViewOptions) => void>();
  element.scrollIntoView = scroll;
  return { element, scroll, scrolls: () => scroll.mock.calls.length };
}

/** Lets the frames of `ms` pass. */
function pass(ms: number) {
  vi.advanceTimersByTime(ms);
}

describe("revealAtTop", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["requestAnimationFrame", "cancelAnimationFrame"] });
  });

  afterEach(() => {
    vi.useRealTimers();
    document.body.replaceChildren();
  });

  it("puts the part at the top at once and keeps it there while the page fills in", () => {
    const { element, scroll, scrolls } = part();
    revealAtTop(element);
    expect(scrolls()).toBe(1);
    expect(scroll).toHaveBeenCalledWith({ block: "start", behavior: "auto" });
    pass(100);
    const kept = scrolls();
    expect(kept).toBeGreaterThan(1);
    // Then the page is the person's again.
    pass(KEEP_AT_TOP_MS + 100);
    const settled = scrolls();
    pass(500);
    expect(scrolls()).toBe(settled);
  });

  it.each(["wheel", "pointerdown", "touchstart", "keydown"])(
    "lets go as soon as the person moves (%s)",
    (type) => {
      const { element, scrolls } = part();
      revealAtTop(element);
      pass(50);
      window.dispatchEvent(new Event(type));
      const moved = scrolls();
      pass(500);
      expect(scrolls()).toBe(moved);
    },
  );

  it("ends early when asked or when the part is gone", () => {
    const first = part();
    const stop = revealAtTop(first.element);
    stop();
    stop();
    pass(500);
    expect(first.scrolls()).toBe(1);

    const second = part();
    revealAtTop(second.element);
    second.element.remove();
    pass(500);
    expect(second.scrolls()).toBe(1);
  });
});
