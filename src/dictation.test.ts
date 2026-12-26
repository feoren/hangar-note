import { describe, expect, it, vi } from "vitest";

import {
  Dictation,
  DICTATION_OFF,
  dictationInsert,
  FINISH_LIMIT_MS,
  type DictationBackend,
  type DictationOutcome,
  parseLevel,
} from "./dictation";

describe("dictationInsert", () => {
  it("separates words and leaves punctuation and brackets alone", () => {
    expect(dictationInsert("", "", " Hallo ")).toBe("Hallo");
    expect(dictationInsert("Hallo", "", "Welt")).toBe(" Welt");
    expect(dictationInsert("Hallo ", "", "Welt")).toBe("Welt");
    expect(dictationInsert("] ", "", "Milch")).toBe("Milch");
    expect(dictationInsert("a.\n", "", "Neu")).toBe("Neu");
    expect(dictationInsert("(", ")", "so")).toBe("so");
    expect(dictationInsert('er sagte "', "", "ja")).toBe("ja");
    expect(dictationInsert('"ja"', "", "und")).toBe(" und");
    expect(dictationInsert("Ende", "", ", aber")).toBe(", aber");
    expect(dictationInsert("Ein", "Wort", "neues")).toBe(" neues ");
    expect(dictationInsert("x", "y", "  ")).toBe("");
  });

  it("puts no spaces between characters of a script without them", () => {
    expect(dictationInsert("買い物", "する", "を")).toBe("を");
    expect(dictationInsert("。", "", "次")).toBe("次");
  });
});

describe("parseLevel", () => {
  it("keeps the meter between zero and one", () => {
    expect(parseLevel(0.4)).toBe(0.4);
    expect(parseLevel(7)).toBe(1);
    expect(parseLevel("loud")).toBe(0);
  });
});

function setup(over: Partial<DictationBackend> = {}) {
  let waiting: DictationOutcome[] = [];
  const backend = {
    start: vi.fn(() => Promise.resolve(1)),
    stop: vi.fn(() => Promise.resolve()),
    cancel: vi.fn(() => Promise.resolve()),
    take: vi.fn(() => Promise.resolve(waiting.splice(0))),
    ...over,
  };
  const dictation = new Dictation(backend);
  dictation.setPrefs({ ...DICTATION_OFF, enabled: true });
  const arrive = async (outcome: DictationOutcome) => {
    waiting = [outcome];
    await dictation.collect();
  };
  return { dictation, backend, arrive };
}

function note(writable = () => true) {
  const written: string[] = [];
  const target = {
    insert: (text: string) => {
      if (!writable()) return false;
      written.push(text);
      return true;
    },
    anchor: () => null,
  };
  return { written, provider: () => target };
}

/** Lets the queued commands run. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

describe("Dictation", () => {
  it("does nothing while off or without a note", () => {
    const { dictation, backend } = setup();
    expect(dictation.press()).toBe(false);
    dictation.register(() => null);
    expect(dictation.press()).toBe(false);
    dictation.register(note().provider);
    dictation.setPrefs(DICTATION_OFF);
    expect(dictation.press()).toBe(false);
    expect(backend.start).not.toHaveBeenCalled();
  });

  it("writes the text into the note it began in, after its stop", async () => {
    const { dictation, backend, arrive } = setup();
    const first = note();
    dictation.register(first.provider);
    expect(dictation.press()).toBe(true);
    dictation.release();
    await settle();
    expect(backend.stop).toHaveBeenCalledOnce();
    expect(dictation.get().mode).toBe("transcribing");
    // Another note opened meanwhile: the text still belongs to the first one.
    const second = note();
    dictation.register(second.provider);
    await arrive({ kind: "text", id: 1, text: "hallo" });
    expect(first.written).toEqual(["hallo"]);
    expect(second.written).toEqual([]);
    expect(dictation.get().mode).toBe("idle");
  });

  it("keeps a text whose note is gone instead of writing it elsewhere", async () => {
    const { dictation, arrive } = setup();
    let open = true;
    const first = note(() => open);
    dictation.register(first.provider);
    dictation.press();
    open = false;
    dictation.release();
    await settle();
    await arrive({ kind: "text", id: 1, text: "bleibt" });
    expect(first.written).toEqual([]);
    expect(dictation.get().kept).toBe("bleibt");
    dictation.dismissKept();
    expect(dictation.get().kept).toBeNull();
  });

  it("cancels a discarded recording and ignores its outcome", async () => {
    const { dictation, backend, arrive } = setup();
    const first = note();
    dictation.register(first.provider);
    dictation.press();
    dictation.discard();
    await settle();
    expect(backend.cancel).toHaveBeenCalledOnce();
    await arrive({ kind: "text", id: 1, text: "nie" });
    expect(first.written).toEqual([]);
    expect(dictation.get().kept).toBeNull();
  });

  it("says why a recording did not start", async () => {
    const { dictation, backend } = setup({
      // The backend's error is its stable name.
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      start: vi.fn(() => Promise.reject("notInstalled")),
    });
    dictation.register(note().provider);
    dictation.press();
    dictation.release();
    await settle();
    expect(dictation.get().problem).toBe("notInstalled");
    expect(dictation.get().mode).toBe("idle");
    expect(backend.stop).not.toHaveBeenCalled();
  });

  it("reports a failed recognition", async () => {
    const { dictation, arrive } = setup();
    dictation.register(note().provider);
    dictation.press();
    await arrive({ kind: "failed", id: 1, reason: "recognition" });
    expect(dictation.get().problem).toBe("recognition");
    expect(dictation.get().mode).toBe("idle");
  });

  it("finishes before a window closes, and at once without a recording", async () => {
    const { dictation, backend, arrive } = setup();
    const first = note();
    dictation.register(first.provider);
    expect(dictation.finishing()).toBeNull();
    dictation.press();
    let over = false;
    void dictation.finishing()?.then(() => {
      over = true;
    });
    await settle();
    expect(backend.stop).toHaveBeenCalledOnce();
    expect(over).toBe(false);
    await arrive({ kind: "text", id: 1, text: "noch da" });
    await settle();
    expect(over).toBe(true);
    expect(first.written).toEqual(["noch da"]);
  });
});

describe("Dictation keeps what was said", () => {
  const words = (id: number, text: string) => ({ kind: "text" as const, id, text });

  it("appends a second text that could not be written to the first", async () => {
    let id = 0;
    const { dictation, arrive } = setup({ start: vi.fn(() => Promise.resolve((id += 1))) });
    dictation.register(note(() => false).provider);
    dictation.press();
    await arrive(words(1, "eins"));
    dictation.press();
    await arrive(words(2, "zwei"));
    expect(dictation.get().kept).toBe("eins\nzwei");
  });

  it("says how a recording ended, and whether a window may go", async () => {
    const { dictation, arrive } = setup();
    dictation.register(note().provider);
    expect(dictation.settle()).toBe(true);
    dictation.press();
    const failed = dictation.finishing();
    await arrive({ kind: "failed", id: 1, reason: "recognition" });
    await expect(failed).resolves.toBe("failed");

    dictation.press();
    const written = dictation.settle();
    await arrive(words(1, "da"));
    await expect(written).resolves.toBe(true);
  });

  it("does not call a window settled when the answer never came", async () => {
    vi.useFakeTimers();
    const { dictation, backend } = setup();
    dictation.register(note().provider);
    dictation.press();
    const settled = dictation.settle();
    await vi.advanceTimersByTimeAsync(FINISH_LIMIT_MS);
    await expect(settled).resolves.toBe(false);
    expect(dictation.get().problem).toBe("recognition");
    expect(backend.cancel).toHaveBeenCalled();
    vi.useRealTimers();
  });

  it("lets a window with kept words go only when asked twice", async () => {
    const { dictation, arrive } = setup();
    dictation.register(note(() => false).provider);
    dictation.press();
    await arrive(words(1, "eins"));
    expect(dictation.settle()).toBe(false);
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    expect(dictation.mayClose()).toBe(false);
    // The second click of a double click came before the note could say why.
    now.mockReturnValue(1_000_300);
    expect(dictation.mayClose()).toBe(false);
    now.mockReturnValue(1_002_000);
    expect(dictation.mayClose()).toBe(true);
    expect(dictation.get().kept).toBe("eins");
    now.mockRestore();
  });

  it("shows the recognition when the backend ended the recording itself", async () => {
    const { dictation, backend } = setup();
    dictation.register(note().provider);
    dictation.press();
    await settle();
    await dictation.stopped(99);
    expect(dictation.get().mode).toBe("recording");
    await dictation.stopped(1);
    expect(dictation.get().mode).toBe("transcribing");
    dictation.release();
    await settle();
    expect(backend.stop).not.toHaveBeenCalled();
  });
});
