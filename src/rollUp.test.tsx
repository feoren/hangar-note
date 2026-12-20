// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  hasTrouble,
  isRollGesture,
  noticeKey,
  parseRollAnswer,
  QUERY_DEADLINE_MS,
  type RollAnswer,
  useRollUp,
} from "./rollUp";

function region(attribute = true): Element {
  const element = document.createElement("span");
  if (attribute) element.setAttribute("data-tauri-drag-region", "");
  return element;
}

describe("the double click that rolls a note", () => {
  it("is the second left click on a part of the header that moves the window", () => {
    expect(isRollGesture({ button: 0, detail: 2, target: region() })).toBe(true);
  });

  it("is not a single click, a third click or another mouse button", () => {
    for (const detail of [0, 1, 3]) {
      expect(isRollGesture({ button: 0, detail, target: region() })).toBe(false);
    }
    expect(isRollGesture({ button: 2, detail: 2, target: region() })).toBe(false);
    expect(isRollGesture({ button: 1, detail: 2, target: region() })).toBe(false);
  });

  it("is not a double click on a button or anything else of the header", () => {
    expect(isRollGesture({ button: 0, detail: 2, target: region(false) })).toBe(false);
    expect(isRollGesture({ button: 0, detail: 2, target: null })).toBe(false);
    expect(isRollGesture({ button: 0, detail: 2, target: window })).toBe(false);
  });
});

describe("what keeps a rolled-up note from staying hidden", () => {
  const calm = {
    saveFailed: false,
    tooLarge: false,
    conflict: false,
    stuck: false,
    gone: false,
    loadFailed: false,
  };

  it("is any one of the notices", () => {
    expect(hasTrouble(calm)).toBe(false);
    expect(hasTrouble({ ...calm, saveFailed: true })).toBe(true);
    expect(hasTrouble({ ...calm, tooLarge: true })).toBe(true);
    expect(hasTrouble({ ...calm, conflict: true })).toBe(true);
    expect(hasTrouble({ ...calm, stuck: true })).toBe(true);
    expect(hasTrouble({ ...calm, gone: true })).toBe(true);
    expect(hasTrouble({ ...calm, loadFailed: true })).toBe(true);
  });
});

describe("the backend's answer", () => {
  it("is read field by field", () => {
    expect(parseRollAnswer({ rolledUp: true, saved: false })).toEqual({
      rolledUp: true,
      saved: false,
    });
    expect(parseRollAnswer({ rolledUp: "yes", saved: true })).toBeNull();
    expect(parseRollAnswer({ rolledUp: true })).toBeNull();
    expect(parseRollAnswer(null)).toBeNull();
    expect(parseRollAnswer(true)).toBeNull();
  });

  it("names its notices with texts every language has", () => {
    expect(noticeKey("failed")).toBe("note.rollFailed");
    expect(noticeKey("notSaved")).toBe("note.rollNotSaved");
  });
});

describe("the roll state of a window", () => {
  let container: HTMLDivElement;
  let root: Root;
  let seen: ReturnType<typeof useRollUp>;

  interface Wiring {
    ask: (rolledUp: boolean) => Promise<RollAnswer>;
    query: () => Promise<boolean>;
    trouble?: boolean;
  }

  function Probe({ ask, query, trouble = false }: Wiring) {
    seen = useRollUp({
      ask,
      query,
      flush: () => Promise.resolve(true),
      trouble,
      onRolled: () => {},
    });
    return null;
  }

  async function mount(wiring: Wiring): Promise<void> {
    act(() => {
      root.render(<Probe {...wiring} />);
    });
    await flushAll();
  }

  async function flushAll(): Promise<void> {
    await act(async () => {
      await Promise.resolve();
      await Promise.resolve();
    });
  }

  beforeEach(() => {
    Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
    vi.useFakeTimers();
    container = document.createElement("div");
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    vi.useRealTimers();
  });

  it("takes the start's answer", async () => {
    await mount({ ask: vi.fn(), query: () => Promise.resolve(true) });
    expect(seen.rolledUp).toBe(true);
  });

  it("keeps the answer of a roll request when the start's answer comes late", async () => {
    let late: (rolled: boolean) => void = () => {};
    const query = () => new Promise<boolean>((resolve) => (late = resolve));
    await mount({ ask: () => Promise.resolve({ rolledUp: true, saved: true }), query });
    await act(async () => {
      await seen.roll(true);
    });
    expect(seen.rolledUp).toBe(true);
    await act(async () => {
      late(false);
      await Promise.resolve();
    });
    expect(seen.rolledUp).toBe(true);
  });

  it("keeps the start's answer when a roll request is refused", async () => {
    let late: (rolled: boolean) => void = () => {};
    const query = () => new Promise<boolean>((resolve) => (late = resolve));
    await mount({ ask: () => Promise.reject(new Error("denied")), query });
    await act(async () => {
      await seen.roll(false);
    });
    expect(seen.notice).toBe("failed");
    await act(async () => {
      late(true);
      await Promise.resolve();
    });
    expect(seen.rolledUp).toBe(true);
  });

  it("asks to roll out when the state stays unknown and a notice is on", async () => {
    const ask = vi.fn(() => Promise.resolve({ rolledUp: false, saved: true }));
    await mount({ ask, query: () => new Promise<boolean>(() => {}), trouble: true });
    expect(ask).not.toHaveBeenCalled();
    act(() => {
      vi.advanceTimersByTime(QUERY_DEADLINE_MS + 1);
    });
    await flushAll();
    expect(ask).toHaveBeenCalledWith(false);
  });

  it("asks to roll out when the question fails and a notice is on", async () => {
    const ask = vi.fn(() => Promise.resolve({ rolledUp: false, saved: true }));
    await mount({ ask, query: () => Promise.reject(new Error("gone")), trouble: true });
    await flushAll();
    expect(ask).toHaveBeenCalledWith(false);
  });

  it("does not ask while the state is known to be open", async () => {
    const ask = vi.fn(() => Promise.resolve({ rolledUp: false, saved: true }));
    await mount({ ask, query: () => Promise.resolve(false), trouble: true });
    await flushAll();
    expect(ask).not.toHaveBeenCalled();
  });

  it("answers a second request that comes before the first is done only once", async () => {
    let done: (answer: RollAnswer) => void = () => {};
    const ask = vi.fn(() => new Promise<RollAnswer>((resolve) => (done = resolve)));
    await mount({ ask, query: () => Promise.resolve(false) });
    act(() => {
      void seen.roll(true);
      void seen.roll(true);
    });
    await flushAll();
    expect(ask).toHaveBeenCalledTimes(1);
    await act(async () => {
      done({ rolledUp: true, saved: true });
      await Promise.resolve();
    });
    expect(seen.rolledUp).toBe(true);
  });
});
