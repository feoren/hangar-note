import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { gatedRead } from "./gatedRead";

/** A read whose answers the test gives, one by one. */
function pendingReads() {
  const done: (() => void)[] = [];
  const read = vi.fn(
    () =>
      new Promise<void>((resolve) => {
        done.push(resolve);
      }),
  );
  const finish = async () => {
    done.shift()?.();
    await vi.advanceTimersByTimeAsync(0);
  };
  return { read, finish };
}

describe("a gated read (ADR 0027)", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("never runs twice at once and follows up once on what was asked meanwhile", async () => {
    const { read, finish } = pendingReads();
    const gate = gatedRead(read, 1000);
    gate.request();
    gate.request();
    gate.request();
    expect(read).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(5000);
    expect(read).toHaveBeenCalledTimes(1);
    await finish();
    // Past the gap already: the one follow-up starts at once.
    expect(read).toHaveBeenCalledTimes(2);
    await finish();
    expect(read).toHaveBeenCalledTimes(2);
  });

  it("starts at most once a second, the last request served when the second is over", async () => {
    const { read, finish } = pendingReads();
    const gate = gatedRead(read, 1000);
    gate.request();
    await finish();
    for (let at = 0; at < 5; at += 1) {
      await vi.advanceTimersByTimeAsync(100);
      gate.request();
    }
    expect(read).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(499);
    expect(read).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(read).toHaveBeenCalledTimes(2);
  });

  it("keeps going after a failed read and stops for good when stopped", async () => {
    const read = vi.fn(() => Promise.reject(new Error("unreadable")));
    const gate = gatedRead(read, 1000);
    gate.request();
    await vi.advanceTimersByTimeAsync(0);
    gate.request();
    gate.stop();
    await vi.advanceTimersByTimeAsync(5000);
    gate.request();
    expect(read).toHaveBeenCalledTimes(1);
  });
});
