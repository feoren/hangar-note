// The text of a locked note on its way to the backend (lockedWriter.ts, ADR 0053).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { LockedSaved } from "./lockedNotes";
import {
  createInputPulse,
  createLockedWriter,
  DRAFT_DELAY_MS,
  INPUT_PULSE_MS,
  RETRY_DELAY_MS,
} from "./lockedWriter";
import { SAVE_DELAY_MS } from "./saver";

const saved: LockedSaved = { is: "saved" };

function writer(
  save = vi.fn<(text: string) => Promise<LockedSaved>>(() => Promise.resolve(saved)),
) {
  const draft = vi.fn<(text: string) => Promise<null>>(() => Promise.resolve(null));
  const onState = vi.fn();
  const onSaved = vi.fn();
  const onLate = vi.fn();
  return {
    draft,
    save,
    onState,
    onSaved,
    onLate,
    writer: createLockedWriter({ text: "one", draft, save, onState, onSaved, onLate }),
  };
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a locked note's writer", () => {
  it("sends a draft within half a second, also of somebody who never pauses", async () => {
    const { writer: made, draft } = writer();
    expect(DRAFT_DELAY_MS).toBeLessThanOrEqual(500);
    for (let at = 0; at < DRAFT_DELAY_MS; at += 100) {
      made.change(`one ${String(at)}`);
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(draft).toHaveBeenCalledTimes(1);
  });

  // "no-view": the backend has not taken the text. Tried again without it, it would say "saved".
  it("tries a failed save again with the text", async () => {
    const save = vi
      .fn<(text: string) => Promise<LockedSaved>>(() => Promise.resolve(saved))
      .mockRejectedValueOnce("disk-full")
      .mockRejectedValueOnce("no-view");
    const { writer: made, onState } = writer(save);
    made.change("two");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(onState).toHaveBeenLastCalledWith("failed", "disk-full");
    expect(made.pending()).toBe(true);
    await vi.advanceTimersByTimeAsync(RETRY_DELAY_MS);
    await vi.advanceTimersByTimeAsync(RETRY_DELAY_MS);
    expect(save.mock.calls).toEqual([["two"], ["two"], ["two"]]);
    expect(made.pending()).toBe(false);
    expect(onState).toHaveBeenLastCalledWith("saved");
  });

  it("sends a text that changed after a failed save", async () => {
    const save = vi
      .fn<(text: string) => Promise<LockedSaved>>(() => Promise.resolve(saved))
      .mockRejectedValueOnce("disk-full");
    const { writer: made } = writer(save);
    made.change("two");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    made.change("three");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(save.mock.calls).toEqual([["two"], ["three"]]);
  });

  it("still holds the text while it tells that the notes were locked", async () => {
    const { writer: made, onLate } = writer(vi.fn(() => Promise.reject(new Error("unused"))));
    made.stop();
    expect(made.text()).toBe("");
    expect(onLate).not.toHaveBeenCalled();

    const texts: string[] = [];
    const late = createLockedWriter({
      text: "one",
      draft: vi.fn<() => Promise<null>>().mockRejectedValue("late"),
      save: () => Promise.resolve(saved),
      onState: () => undefined,
      onSaved: () => undefined,
      onLate: () => texts.push(late.text()),
    });
    late.change("two");
    await vi.advanceTimersByTimeAsync(DRAFT_DELAY_MS);
    expect(texts).toEqual(["two"]);
    expect(late.text()).toBe("");
  });

  it("sends and says nothing once stopped", async () => {
    const { writer: made, save, draft, onState } = writer();
    made.change("two");
    onState.mockClear();
    made.stop();
    made.change("three");
    await vi.advanceTimersByTimeAsync(RETRY_DELAY_MS);
    expect(save).not.toHaveBeenCalled();
    expect(draft).not.toHaveBeenCalled();
    expect(onState).not.toHaveBeenCalled();
  });
});

it("tells of somebody at most every five seconds", () => {
  let now = 0;
  const send = vi.fn();
  const pulse = createInputPulse(send, () => now);
  pulse();
  now = INPUT_PULSE_MS - 1;
  pulse();
  expect(send).toHaveBeenCalledTimes(1);
  now = INPUT_PULSE_MS;
  pulse();
  expect(send).toHaveBeenCalledTimes(2);
});
