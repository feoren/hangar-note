// @vitest-environment happy-dom

import { afterEach, describe, expect, it, vi } from "vitest";

import { followRoom, OUTLINE_WIDTH } from "./pageRoom";

/** A pane whose width the test sets, and the observer that watches it. */
function pane(width: number) {
  const body = document.createElement("div");
  Object.defineProperty(body, "clientWidth", { get: () => width, configurable: true });
  const watch = { resized: () => {}, disconnect: vi.fn() };
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        watch.resized = callback;
      }
      observe() {}
      disconnect() {
        watch.disconnect();
      }
    },
  );
  const resize = (next: number) => {
    width = next;
    watch.resized();
  };
  return { body, watch, resize };
}

afterEach(() => vi.unstubAllGlobals());

describe("the room of the page", () => {
  it("knows its width at once and after every change", () => {
    const { body, resize } = pane(OUTLINE_WIDTH - 1);
    followRoom(body);
    expect(body.style.getPropertyValue("--pane")).toBe(`${String(OUTLINE_WIDTH - 1)}px`);
    expect(body.hasAttribute("data-wide")).toBe(false);
    resize(OUTLINE_WIDTH);
    expect(body.style.getPropertyValue("--pane")).toBe(`${String(OUTLINE_WIDTH)}px`);
    expect(body.hasAttribute("data-wide")).toBe(true);
  });

  it("keeps the last width while the page is hidden", () => {
    const { body, resize } = pane(900);
    followRoom(body);
    resize(0);
    expect(body.style.getPropertyValue("--pane")).toBe("900px");
    expect(body.hasAttribute("data-wide")).toBe(true);
  });

  it("stops watching a page that leaves", () => {
    const { body, watch } = pane(900);
    followRoom(body)?.();
    expect(watch.disconnect).toHaveBeenCalledOnce();
    expect(followRoom(null)).toBeUndefined();
  });
});
