import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  CONTROL_HOLD_DELAY_MS,
  isDictationChord,
  KeyHold,
  startsDictation,
  type KeyInfo,
} from "./shortcuts";

const key = (code: string, extra: Partial<KeyInfo & { repeat: boolean }> = {}) => ({
  key: code,
  code,
  ctrlKey: false,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  repeat: false,
  ...extra,
});

function hold(dictationKey: ConstructorParameters<typeof KeyHold>[0]) {
  const handlers = { onStart: vi.fn(), onEnd: vi.fn(), onDiscard: vi.fn() };
  return { held: new KeyHold(dictationKey, handlers), ...handlers };
}

describe("the dictation key", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("never matches AltGr or an F key with a modifier", () => {
    expect(startsDictation("controlRight", key("ControlLeft", { ctrlKey: true }))).toBe(false);
    expect(startsDictation("controlRight", key("ControlRight", { altKey: true }))).toBe(false);
    expect(startsDictation("f10", key("F10", { shiftKey: true }))).toBe(false);
    expect(startsDictation("f9", key("F9"))).toBe(true);
    expect(isDictationChord(key("Space", { ctrlKey: true }))).toBe(false);
    expect(isDictationChord(key("Space", { ctrlKey: true, shiftKey: true }))).toBe(true);
  });

  it("records an F key once per hold", () => {
    const { held, onStart, onEnd } = hold("f8");
    expect(held.keydown(key("F8"))).toBe(true);
    held.keydown(key("F8", { repeat: true }));
    expect(onStart).toHaveBeenCalledOnce();
    expect(held.keyup(key("F8"))).toBe(true);
    expect(onEnd).toHaveBeenCalledOnce();
  });

  it("waits before right Ctrl records, so a shortcut never opens the microphone", () => {
    const { held, onStart, onDiscard } = hold("controlRight");
    held.keydown(key("ControlRight", { ctrlKey: true }));
    held.keydown(key("KeyC", { ctrlKey: true }));
    vi.advanceTimersByTime(CONTROL_HOLD_DELAY_MS);
    expect(onStart).not.toHaveBeenCalled();
    expect(onDiscard).not.toHaveBeenCalled();
  });

  it("drops what a late shortcut or click made of a running hold", () => {
    const { held, onStart, onEnd, onDiscard } = hold("controlRight");
    held.keydown(key("ControlRight", { ctrlKey: true }));
    vi.advanceTimersByTime(CONTROL_HOLD_DELAY_MS);
    expect(onStart).toHaveBeenCalledOnce();
    held.pointer();
    held.keyup(key("ControlRight"));
    expect(onDiscard).toHaveBeenCalledOnce();
    expect(onEnd).not.toHaveBeenCalled();
  });

  it("ends the hold when the window loses the focus, and the chord on any of its keys", () => {
    const lost = hold("f9");
    lost.held.keydown(key("F9"));
    lost.held.release();
    expect(lost.onEnd).toHaveBeenCalledOnce();

    const chord = hold("ctrlShiftSpace");
    chord.held.keydown(key("Space", { ctrlKey: true, shiftKey: true }));
    chord.held.keyup({ key: "Shift", code: "ShiftLeft" });
    expect(chord.onEnd).toHaveBeenCalledOnce();
  });
});
