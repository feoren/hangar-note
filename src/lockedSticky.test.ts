// A locked note on the desktop (lockedSticky.ts, ADR 0053).
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { COPIED_MS } from "./lockedArea";
import { COPY_ID, fakeBackend, later, note, TEXT, TITLE } from "./lockedFake.testing";
import type { LockedNote, LockedStickyStatus } from "./lockedNotes";
import { LockedSticky } from "./lockedSticky";
import { SAVE_DELAY_MS } from "./saver";

const state = (patch: Partial<LockedStickyStatus> = {}): LockedStickyStatus => ({
  phase: "locked",
  session: null,
  otherVault: false,
  charactersMissing: false,
  ...patch,
});
const OPEN = state({ phase: "unlocked", session: 7 });

const settle = async () => {
  for (let turn = 0; turn < 30; turn += 1) await Promise.resolve();
};

function sticky(first = OPEN) {
  const now = { status: first };
  const backend = {
    ...fakeBackend(),
    lockedStickyStatus: vi.fn(() => Promise.resolve(now.status)),
    lockedStickyUnlock: vi.fn(() => {
      now.status = OPEN;
      return Promise.resolve(OPEN);
    }),
    lockedStickyOpen: vi.fn(() => Promise.resolve(note())),
    lockedStickyClose: vi.fn<
      (session: number | null, opening: number | null, text: string | null) => Promise<null>
    >(() => Promise.resolve(null)),
  };
  const openHub = vi.fn();
  const made = new LockedSticky(backend, {
    commit: (change) => {
      change();
    },
    openHub,
  });
  return { backend, sticky: made, now, openHub };
}

const holdsNothing = (made: LockedSticky) => {
  const all = JSON.stringify(made.get());
  for (const secret of [TITLE, "secret words"]) expect(all).not.toContain(secret);
  expect(made.text()).toBe("");
};

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a locked note on the desktop", () => {
  it("starts covered, reports that and reads its note only while the notes are open", async () => {
    const { backend, sticky: made, now } = sticky(state());
    await made.start();
    expect(backend.lockedDrawn).toHaveBeenCalledTimes(1);
    expect(backend.lockedStickyOpen).not.toHaveBeenCalled();
    now.status = OPEN;
    await made.refresh();
    expect(made.get().note?.text).toBe(TEXT);
  });

  it("is empty before it answers a cover, and answers every one", async () => {
    const { backend, sticky: made, now } = sticky();
    await made.start();
    made.change("typed last");
    now.status = state();
    backend.lockedDrawn.mockClear();
    backend.lockedDrawn.mockImplementationOnce(() => {
      holdsNothing(made);
      return Promise.resolve(null);
    });
    made.cover();
    made.cover();
    expect(backend.lockedDrawn).toHaveBeenCalledTimes(2);
    expect(backend.lockedHandedOver.mock.calls).toEqual([
      [7, 1, "typed last"],
      [7, 1, null],
    ]);
    await settle();
    holdsNothing(made);
  });

  it("drops a note that arrives after the cover", async () => {
    const { backend, sticky: made, now } = sticky();
    const read = later<LockedNote>();
    backend.lockedStickyOpen.mockReturnValueOnce(read.promise);
    void made.start();
    await settle();
    now.status = state();
    made.cover();
    read.resolve(note());
    await settle();
    holdsNothing(made);
  });

  it("stays covered while other locked notes are open", async () => {
    const { backend, sticky: made } = sticky({ ...OPEN, otherVault: true });
    await made.start();
    expect(backend.lockedStickyOpen).not.toHaveBeenCalled();
    expect(made.get().note).toBeNull();
  });

  it("leads to the notes area where only the code helps, and nowhere on a no", async () => {
    const { backend, sticky: made, openHub } = sticky(state());
    await made.start();
    backend.lockedStickyUnlock.mockRejectedValueOnce("device-cancelled");
    await made.unlock();
    expect(openHub).not.toHaveBeenCalled();
    backend.lockedStickyUnlock.mockRejectedValueOnce("no-device-slot");
    await made.unlock();
    expect(openHub).toHaveBeenCalledTimes(1);
    expect(made.get().busy).toBe(false);
    await made.unlock();
    expect(made.get().note?.id).toBe(note().id);
  });

  it("goes on in the copy a save became", async () => {
    const { backend, sticky: made } = sticky();
    await made.start();
    backend.lockedSave.mockResolvedValueOnce({ is: "saved-as-copy", id: COPY_ID });
    made.change("mine");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(made.get()).toMatchObject({ note: { id: COPY_ID }, told: "savedAsCopy" });
    expect(made.text()).toBe("mine");
  });

  it("never reads over what is being typed", async () => {
    const { backend, sticky: made } = sticky();
    await made.start();
    made.change("mine");
    backend.lockedStickyOpen.mockResolvedValueOnce(
      note({ text: "theirs", version: "b".repeat(64) }),
    );
    await made.refresh();
    expect(made.text()).toBe("mine");
  });

  it("goes on with the earlier text's number while it keeps the editor", async () => {
    const { backend, sticky: made } = sticky();
    await made.start();
    const read = later<LockedNote>();
    backend.lockedStickyOpen.mockReturnValueOnce(read.promise);
    void made.refresh();
    await settle();
    // Typed and saved before the answer comes: it is late all the same.
    made.change("mine");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    read.resolve(note({ opening: 2, text: "theirs", version: "b".repeat(64) }));
    await settle();
    expect(made.text()).toBe("mine");
    made.change("mine, more");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(backend.lockedSave.mock.calls).toEqual([
      [7, 1, "mine"],
      [7, 1, "mine, more"],
    ]);
    expect(backend.lockedDraft.mock.calls.every(([, opening]) => opening === 1)).toBe(true);
    made.change("last");
    await made.close();
    expect(backend.lockedStickyClose).toHaveBeenCalledWith(7, 1, "last");
  });

  it("hands over the earlier text with its number when a lock comes before the answer", async () => {
    const { backend, sticky: made, now } = sticky();
    await made.start();
    const read = later<LockedNote>();
    backend.lockedStickyOpen.mockReturnValueOnce(read.promise);
    void made.refresh();
    await settle();
    now.status = state();
    made.cover();
    read.resolve(note({ opening: 2, text: "theirs", version: "b".repeat(64) }));
    await settle();
    expect(backend.lockedHandedOver.mock.calls).toEqual([[7, 1, TEXT]]);
    holdsNothing(made);
  });

  it.each([
    { text: "theirs", version: "b".repeat(64) },
    { text: TEXT, version: "b".repeat(64) },
    { text: TEXT },
  ])("takes the new number with the text that was read: %o", async (patch) => {
    const { backend, sticky: made } = sticky();
    await made.start();
    backend.lockedStickyOpen.mockResolvedValueOnce(note({ opening: 2, ...patch }));
    await made.refresh();
    made.change("mine");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(backend.lockedSave.mock.calls).toEqual([[7, 2, "mine"]]);
  });

  it("keeps the editor when a save from here changed the version only", async () => {
    const { backend, sticky: made } = sticky();
    await made.start();
    const { key } = made.get();
    made.change("mine");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    const version = "b".repeat(64);
    backend.lockedStickyOpen.mockResolvedValueOnce(note({ text: "mine", version }));
    await made.refresh();
    expect(made.get()).toMatchObject({ key, note: { version } });
    expect(made.text()).toBe("mine");
    backend.lockedStickyOpen.mockResolvedValueOnce(
      note({ text: "theirs", version: "c".repeat(64) }),
    );
    await made.refresh();
    expect(made.get().key).toBe(key + 1);
    expect(made.text()).toBe("theirs");
  });

  it("takes no more letters while it closes, and takes them again when it cannot", async () => {
    const { backend, sticky: made } = sticky();
    await made.start();
    backend.lockedStickyClose.mockImplementationOnce(() => {
      expect(made.get().closing).toBe(true);
      return Promise.reject(new Error("no"));
    });
    await made.close();
    expect(made.get().closing).toBe(false);
  });

  it("says for some seconds that a text was copied", async () => {
    const { sticky: made } = sticky();
    await made.start();
    await made.copy("words");
    expect(made.get().told).toBe("copied");
    await vi.advanceTimersByTimeAsync(COPIED_MS);
    expect(made.get().told).toBeNull();
  });

  it("closes covered when the notes were locked meanwhile", async () => {
    const { backend, sticky: made, now } = sticky();
    await made.start();
    made.change("typed last");
    now.status = state();
    backend.lockedStickyClose.mockRejectedValueOnce("late");
    await made.close();
    expect(backend.lockedStickyClose.mock.calls).toEqual([
      [7, 1, "typed last"],
      [null, null, null],
    ]);
    expect(backend.lockedHandedOver).toHaveBeenCalledWith(7, 1, "typed last");
    holdsNothing(made);
  });
});
