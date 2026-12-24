// The locked notes in the notes area (lockedArea.ts, ADR 0053): what a cover takes, which answers
// are dropped, and the questions nothing goes out without.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  COPIED_MS,
  folderMissing,
  hasReminders,
  LockedArea,
  lockedScreen,
  notesElsewhere,
  placesToOpen,
  setUpElsewhere,
  writableHere,
} from "./lockedArea";
import {
  closed,
  CODE,
  COPY_ID,
  fakeBackend,
  FORMER,
  HOME,
  later,
  news,
  none,
  note,
  NOTE_ID,
  opened,
  row,
  TEXT,
  TITLE,
  vault,
} from "./lockedFake.testing";
import type { LockedList } from "./lockedNotes";
import { SAVE_DELAY_MS } from "./saver";

const settle = async () => {
  for (let turn = 0; turn < 30; turn += 1) await Promise.resolve();
};

function area(status = opened()) {
  const backend = fakeBackend();
  backend.now.status = status;
  const forget = vi.fn();
  const made = new LockedArea(backend, {
    commit: (change) => {
      change();
    },
    forget,
    untitledTitles: ["Untitled"],
  });
  const plain = {
    onPlainChanged: vi.fn(),
    releasePlain: vi.fn(() => Promise.resolve(true)),
  };
  made.connect(plain);
  const locks = () => {
    backend.now.status = closed();
    made.cover();
  };
  return { backend, area: made, forget, plain, locks };
}

const shown = async (status = opened()) => {
  const made = area(status);
  await made.area.start();
  await made.area.show();
  return made;
};

/** Nothing of a locked note is in the state, wherever it hid. */
const holdsNothing = (made: LockedArea) => {
  const all = JSON.stringify(made.get());
  for (const secret of [TITLE, "secret words", CODE]) expect(all).not.toContain(secret);
  expect(made.text()).toBe("");
};

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a cover", () => {
  it("empties the page before it answers, and hands over what was typed last", async () => {
    const { backend, area: made, forget, locks } = await shown();
    await made.open(NOTE_ID);
    made.search("lantern");
    made.change(`${TEXT} and more`);
    backend.lockedDrawn.mockClear();
    backend.lockedDrawn.mockImplementationOnce(() => {
      holdsNothing(made);
      expect(backend.lockedHandedOver).not.toHaveBeenCalled();
      return Promise.resolve(null);
    });
    locks();
    expect(backend.lockedDrawn).toHaveBeenCalledTimes(1);
    expect(backend.lockedHandedOver).toHaveBeenCalledWith(7, 1, `${TEXT} and more`);
    expect(forget).toHaveBeenCalled();
    await settle();
    expect(lockedScreen(made.get())).toBe("unlock");
  });

  it("is answered twice when it comes twice", async () => {
    const { backend, area: made, locks } = await shown();
    await made.open(NOTE_ID);
    backend.lockedDrawn.mockClear();
    locks();
    made.cover();
    expect(backend.lockedDrawn).toHaveBeenCalledTimes(2);
    expect(backend.lockedHandedOver.mock.calls).toEqual([
      [7, 1, TEXT],
      [7, 1, null],
    ]);
  });

  it("takes the new code with it, and the page starts over", async () => {
    const { backend, area: made } = await shown(none());
    await made.beginSetUp();
    expect(made.get().setUp?.code).toBe(CODE);
    made.cover();
    holdsNothing(made);
    await settle();
    expect(lockedScreen(made.get())).toBe("intro");
    expect(backend.lockedDrawn).toHaveBeenCalled();
  });

  it.each(["list", "note", "versions", "search", "code"] as const)(
    "drops an answer that comes after it: %s",
    async (what) => {
      const { backend, area: made, locks } = await shown(what === "code" ? none() : opened());
      const list = later<LockedList & { misplaced: never[] }>();
      const read = later<ReturnType<typeof note>>();
      const code = later<{ code: string; asked: [number, number]; vault: string }>();
      if (what === "list") {
        backend.lockedList.mockReturnValueOnce(list.promise);
        void made.refresh();
      } else if (what === "note") {
        backend.lockedOpen.mockReturnValueOnce(read.promise);
        void made.open(NOTE_ID);
      } else if (what === "versions") {
        await made.open(NOTE_ID);
        const text = later<string>();
        backend.lockedReadVersion.mockReturnValueOnce(text.promise);
        const asked = made.versionText("1-e");
        const refused = expect(asked).rejects.toThrow("no version");
        locks();
        text.resolve(TEXT);
        await refused;
      } else if (what === "search") {
        made.search("lantern");
      } else {
        backend.lockedBeginSetUp.mockReturnValueOnce(code.promise);
        void made.beginSetUp();
      }
      await settle();
      locks();
      list.resolve({
        rows: [{ ...note(), onDesktop: false }],
        damaged: 0,
        newer: 0,
        foreign: 0,
        misplaced: [],
      });
      read.resolve(note());
      code.resolve({ code: CODE, asked: [1, 4], vault: HOME });
      await vi.advanceTimersByTimeAsync(1000);
      holdsNothing(made);
    },
  );

  it("comes from a call that was too late as well", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    backend.now.status = closed();
    backend.lockedRename.mockRejectedValueOnce("late");
    await made.rename(NOTE_ID, "Other");
    holdsNothing(made);
    expect(made.get().problem).toBe("late");
    expect(backend.lockedHandedOver).toHaveBeenCalledWith(7, 1, TEXT);
  });
});

describe("leaving the page", () => {
  it("empties it, saves the text and tells the backend", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    made.change("changed");
    made.hide();
    holdsNothing(made);
    await settle();
    expect(backend.lockedClose).toHaveBeenCalledWith(7, 1, "changed");
    expect(backend.lockedLeave).toHaveBeenCalledWith(7);
  });

  it("tells the backend of a text that closing refused, so that it is told as missing", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    made.change("changed");
    backend.lockedClose.mockRejectedValueOnce("too-large");
    made.hide();
    await settle();
    expect(backend.lockedHandedOver.mock.calls).toEqual([[7, 1, "changed"]]);
    expect(backend.lockedLeave).toHaveBeenCalledWith(7);
  });

  it("drops what arrives afterwards", async () => {
    const { backend, area: made } = await shown();
    const read = later<ReturnType<typeof note>>();
    backend.lockedOpen.mockReturnValueOnce(read.promise);
    void made.open(NOTE_ID);
    await settle();
    made.hide();
    read.resolve(note());
    await settle();
    holdsNothing(made);
    expect(made.get().opened).toBeNull();
  });

  it("locked on the way out, it covers first and leaves again", async () => {
    const { backend, area: made } = await shown();
    backend.lockedLeave.mockRejectedValueOnce("late");
    backend.lockedDrawn.mockClear();
    made.hide();
    await settle();
    expect(backend.lockedDrawn).toHaveBeenCalledTimes(1);
    expect(backend.lockedLeave.mock.calls).toEqual([[7], [null]]);
  });

  it("hands over the last text when the lock overtakes its closing, and keeps it no longer", async () => {
    const { backend, area: made, locks } = await shown();
    await made.open(NOTE_ID);
    made.change("typed last");
    const closing = later<null>();
    backend.lockedClose.mockReturnValueOnce(closing.promise);
    made.hide();
    await settle();
    locks();
    expect(backend.lockedHandedOver).toHaveBeenLastCalledWith(7, 1, "typed last");
    holdsNothing(made);
    closing.reject("late");
    await settle();
    made.cover();
    expect(backend.lockedHandedOver).toHaveBeenLastCalledWith(7, 1, null);
  });

  it("forgets the last text once it is saved", async () => {
    const { backend, area: made, locks } = await shown();
    await made.open(NOTE_ID);
    made.change("typed last");
    made.hide();
    await settle();
    locks();
    expect(backend.lockedHandedOver).toHaveBeenLastCalledWith(7, 1, null);
  });

  it("ends a set-up nobody finished", async () => {
    const { backend, area: made } = await shown(none());
    await made.beginSetUp();
    made.hide();
    await settle();
    expect(backend.lockedCancelSetUp).toHaveBeenCalled();
    expect(made.get().setUp).toBeNull();
  });
});

describe("the set-up", () => {
  const begun = async (status = none()) => {
    const made = await shown(status);
    await made.area.beginSetUp();
    return made;
  };
  const through = () => closed({ home: { is: "ready", vault: "new-vault" } });

  it("asks for nothing before the backend knows of the page", async () => {
    const { backend, area: made } = area();
    const entered = later<null>();
    backend.lockedEnter.mockReturnValueOnce(entered.promise);
    void made.show();
    await settle();
    expect(backend.lockedList).not.toHaveBeenCalled();
    expect(lockedScreen(made.get())).toBe("loading");
    entered.resolve(null);
    await settle();
    expect(lockedScreen(made.get())).toBe("open");
  });

  it.each(["late", "no-set-up", "exists"])(
    "tells that the code is valid when it is, whatever its end answered: %s",
    async (code) => {
      const { backend, area: made } = await begun();
      backend.lockedFinishSetUp.mockRejectedValueOnce(code);
      backend.now.status = through();
      await made.finishSetUp("BBBB", "EEEE");
      await settle();
      expect(made.get().told).toBe("setUpDone");
      expect(made.get().problem).not.toBe("no-set-up");
      expect(made.get().setUp).toBeNull();
      expect(backend.lockedCancelSetUp).not.toHaveBeenCalled();
    },
  );

  it("says that the code is worth nothing only when it is so", async () => {
    const { backend, area: made } = await begun();
    backend.lockedFinishSetUp.mockRejectedValueOnce("no-set-up");
    await made.finishSetUp("BBBB", "EEEE");
    expect(made.get()).toMatchObject({ problem: "no-set-up", told: null, setUp: null });
  });

  it("keeps the code on screen after a slip", async () => {
    const { backend, area: made } = await begun();
    backend.lockedFinishSetUp.mockRejectedValueOnce("groups-differ");
    await made.finishSetUp("BBBB", "XXXX");
    expect(made.get().setUp?.code).toBe(CODE);
    expect(made.get().problem).toBe("groups-differ");
  });

  it("offers Hello at its end, and then the notes", async () => {
    const { backend, area: made } = await begun();
    backend.lockedFinishSetUp.mockImplementationOnce(() => {
      backend.now.status = opened();
      return Promise.resolve({ session: 7, vault: HOME, trouble: null, news: news() });
    });
    await made.finishSetUp("BBBB", "EEEE");
    expect(lockedScreen(made.get())).toBe("hello");
    made.codeOnly();
    expect(lockedScreen(made.get())).toBe("open");
    expect(backend.lockedAddDevice).not.toHaveBeenCalled();
  });
});

describe("starting over", () => {
  const sent = (backend: ReturnType<typeof fakeBackend>) =>
    backend.lockedBeginSetUp.mock.calls.map(([startOver]) => startOver);

  it("never goes out without its question", async () => {
    const { backend, area: made } = await shown(closed());
    await made.startOver();
    made.ask({ is: "folderMissing" });
    await made.startOver();
    await made.beginSetUp();
    await made.cancelSetUp();
    expect(sent(backend)).toEqual([false]);
    made.askStartOver();
    expect(made.get().ask).toEqual({ is: "startOver" });
    await made.startOver();
    expect(sent(backend)).toEqual([false, true]);
  });

  it("asks about the drive first when the folder is only away", async () => {
    const away = closed({ home: { is: "trouble", code: "no-vault" }, vaults: [] });
    const { area: made } = await shown(away);
    expect(lockedScreen(made.get())).toBe("closed");
    made.askStartOver();
    expect(made.get().ask).toEqual({ is: "folderMissing" });
  });
});

describe("Windows Hello", () => {
  it("takes an unconfirmed device only after a yes", async () => {
    const { backend, area: made } = await shown();
    backend.lockedPrepareDevice.mockResolvedValue("unconfirmed");
    made.offerHello();
    await made.addHelloAnyway();
    expect(backend.lockedAddDevice).not.toHaveBeenCalled();
    await made.addHello();
    expect(made.get().hello).toBe("unconfirmed");
    expect(backend.lockedAddDevice).not.toHaveBeenCalled();
    made.codeOnly();
    expect(backend.lockedCancelDevice).toHaveBeenCalledTimes(1);
    await made.addHello();
    await made.addHelloAnyway();
    expect(backend.lockedAddDevice.mock.calls).toEqual([[7, true]]);
  });

  it("takes a confirmed device at once, without saying it accepts another", async () => {
    const { backend, area: made } = await shown();
    await made.addHello();
    expect(backend.lockedAddDevice.mock.calls).toEqual([[7, false]]);
    expect(made.get().told).toBe("helloAdded");
  });
});

describe("removing Windows Hello", () => {
  it("never goes out without its question, and once with a yes", async () => {
    const { backend, area: made } = await shown();
    await made.removeHello();
    made.askRemoveHello();
    expect(made.get().ask).toEqual({ is: "removeHello" });
    expect(backend.lockedRemoveDevice).not.toHaveBeenCalled();
    await made.removeHello();
    await made.removeHello();
    expect(backend.lockedRemoveDevice.mock.calls).toEqual([[7]]);
    expect(made.get()).toMatchObject({ ask: null, told: "helloRemoved" });
  });
});

const listOf = (...rows: LockedList["rows"]): LockedList => ({
  rows,
  damaged: 0,
  newer: 0,
  foreign: 0,
  misplaced: [],
});

describe("the open note", () => {
  it("goes on in the copy a save became, with the text as it stands", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    const key = made.get().opened?.key;
    backend.lockedSave.mockResolvedValueOnce({ is: "saved-as-copy", id: COPY_ID });
    made.change(`${TEXT}!`);
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(made.get().opened).toMatchObject({ key, note: { id: COPY_ID } });
    expect(made.get().told).toBe("savedAsCopy");
    expect(made.text()).toBe(`${TEXT}!`);
  });

  it.each([
    ["renamed", "lockedRename", (made: LockedArea) => made.rename(NOTE_ID, "Mine")],
    ["recolored", "lockedSetColor", (made: LockedArea) => made.recolor(NOTE_ID, "mint")],
    ["deleted", "lockedDelete", (made: LockedArea) => made.delete(NOTE_ID)],
    ["put on the desktop", "lockedToDesktop", (made: LockedArea) => made.toDesktop(NOTE_ID)],
    ["given back its text", "lockedRemoveLock", (made: LockedArea) => made.removeLock(NOTE_ID)],
  ] as const)("is saved before it is %s: the copy is meant, not the other note", async (...one) => {
    const [, call, work] = one;
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    backend.lockedSave.mockResolvedValueOnce({ is: "saved-as-copy", id: COPY_ID });
    made.change(`${TEXT}!`);
    await work(made);
    const calls: unknown[][] = backend[call].mock.calls;
    expect(calls.map((sent) => sent[1])).toEqual([COPY_ID]);
  });

  it.each([
    ["renamed", "lockedRename", (made: LockedArea) => made.rename(NOTE_ID, "Mine")],
    ["deleted", "lockedDelete", (made: LockedArea) => made.delete(NOTE_ID)],
  ] as const)("is not %s while its text cannot be saved", async (...one) => {
    const [, call, work] = one;
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    backend.lockedSave.mockRejectedValueOnce("not-saved");
    made.change(`${TEXT}!`);
    await work(made);
    expect(backend[call]).not.toHaveBeenCalled();
    expect(made.get()).toMatchObject({ closing: false, saveProblem: "not-saved" });
    expect(made.text()).toBe(`${TEXT}!`);
  });

  it("stays when closing it fails", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    backend.lockedClose.mockRejectedValueOnce("not-saved");
    expect(await made.closeNote()).toBe(false);
    expect(made.get().opened).not.toBeNull();
    expect(made.get().problem).toBe("not-saved");
  });

  it("takes no more letters while it closes, and takes them again when it cannot", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    const closing = later<null>();
    backend.lockedClose.mockImplementationOnce(() => {
      // Read only before the text is taken: nothing typed after it could be lost.
      expect(made.get().closing).toBe(true);
      return closing.promise;
    });
    const closed = made.closeNote();
    expect(made.get().closing).toBe(true);
    closing.reject("not-saved");
    expect(await closed).toBe(false);
    expect(made.get().closing).toBe(false);
    expect(await made.closeNote()).toBe(true);
    expect(made.get().closing).toBe(false);
  });

  it("never reads another PC's text over what is typed meanwhile", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    const read = later<ReturnType<typeof note>>();
    backend.lockedOpen.mockReturnValueOnce(read.promise);
    backend.lockedList.mockResolvedValue(listOf(row({ updated: 9 })));
    void made.refresh();
    await settle();
    expect(backend.lockedOpen).toHaveBeenCalledTimes(2);
    const key = made.get().opened?.key;
    made.change("mine");
    read.resolve(note({ text: "theirs", version: "b".repeat(64) }));
    await settle();
    expect(made.text()).toBe("mine");
    expect(made.get().opened?.key).toBe(key);
    expect(made.get().busy).toBeNull();
  });

  it("shows another PC's text while nothing is typed", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    backend.lockedOpen.mockResolvedValueOnce(note({ text: "theirs", version: "b".repeat(64) }));
    backend.lockedList.mockResolvedValue(listOf(row({ updated: 9 })));
    await made.refresh();
    expect(made.text()).toBe("theirs");
  });

  it("goes on with the earlier text's number while it keeps the editor", async () => {
    const { backend, area: made } = await shown();
    await made.open(NOTE_ID);
    const read = later<ReturnType<typeof note>>();
    backend.lockedOpen.mockReturnValueOnce(read.promise);
    backend.lockedList.mockResolvedValue(listOf(row({ updated: 9 })));
    void made.refresh();
    await settle();
    // Typed, saved and taken back again before the answer comes: it is late all the same.
    made.change("mine");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    made.change(TEXT);
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    read.resolve(note({ opening: 2, text: "theirs", version: "b".repeat(64) }));
    await settle();
    expect(made.text()).toBe(TEXT);
    made.change("mine again");
    await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
    expect(backend.lockedSave.mock.calls).toEqual([
      [7, 1, "mine"],
      [7, 1, TEXT],
      [7, 1, "mine again"],
    ]);
    expect(backend.lockedDraft.mock.calls.every(([, opening]) => opening === 1)).toBe(true);
    await made.closeNote();
    expect(backend.lockedClose).toHaveBeenLastCalledWith(7, 1, null);
  });

  it("hands over the earlier text with its number when a lock comes before the answer", async () => {
    const { backend, area: made, locks } = await shown();
    await made.open(NOTE_ID);
    const read = later<ReturnType<typeof note>>();
    backend.lockedOpen.mockReturnValueOnce(read.promise);
    backend.lockedList.mockResolvedValue(listOf(row({ updated: 9 })));
    void made.refresh();
    await settle();
    locks();
    read.resolve(note({ opening: 2, text: "theirs", version: "b".repeat(64) }));
    await settle();
    expect(backend.lockedHandedOver.mock.calls).toEqual([[7, 1, TEXT]]);
    holdsNothing(made);
  });

  it.each(["theirs", TEXT])(
    "takes the new number with the text that was read: %s",
    async (text) => {
      const { backend, area: made } = await shown();
      await made.open(NOTE_ID);
      backend.lockedOpen.mockResolvedValueOnce(note({ opening: 2, text, version: "b".repeat(64) }));
      backend.lockedList.mockResolvedValue(listOf(row({ updated: 9 })));
      await made.refresh();
      made.change("mine");
      await vi.advanceTimersByTimeAsync(SAVE_DELAY_MS);
      expect(backend.lockedSave.mock.calls).toEqual([[7, 2, "mine"]]);
    },
  );

  it("discards an empty new note after the lock that came over it", async () => {
    const { backend, area: made, locks } = await shown();
    backend.lockedOpen.mockResolvedValue(note({ id: COPY_ID, title: "Untitled", text: "" }));
    await made.create("Untitled", "mint");
    locks();
    await settle();
    expect(backend.lockedDiscardBlank).not.toHaveBeenCalled();
    backend.now.status = opened({ session: 8 });
    // The times say nothing: another PC's clock may be slow. The backend looks at the note itself.
    backend.lockedList.mockResolvedValueOnce(listOf(row({ id: COPY_ID, created: 5, updated: 6 })));
    await made.refresh();
    await settle();
    expect(backend.lockedDiscardBlank.mock.calls).toEqual([[8, COPY_ID]]);
    expect(backend.lockedDelete).not.toHaveBeenCalled();
    expect(backend.lockedPurge).not.toHaveBeenCalled();
  });

  it("keeps a note that was written in, here or on another PC", async () => {
    for (const how of ["typed", "read", "read at once"]) {
      const { backend, area: made, locks } = await shown();
      const fresh = note({ id: COPY_ID, title: "Untitled", text: "" });
      const theirs = note({ ...fresh, opening: 2, text: "theirs", version: "b".repeat(64) });
      backend.lockedOpen.mockResolvedValue(how === "read at once" ? theirs : fresh);
      backend.lockedList.mockResolvedValue(listOf(row({ id: COPY_ID, created: 5, updated: 5 })));
      await made.create("Untitled", "mint");
      if (how === "typed") made.change("words");
      if (how === "read") {
        backend.lockedOpen.mockResolvedValue(theirs);
        backend.lockedList.mockResolvedValue(listOf(row({ id: COPY_ID, created: 5, updated: 6 })));
        await made.refresh();
        expect(made.text()).toBe("theirs");
      }
      locks();
      await settle();
      backend.now.status = opened({ session: 8 });
      backend.lockedList.mockResolvedValue(listOf(row({ id: COPY_ID, created: 5, updated: 5 })));
      await made.refresh();
      await made.refresh();
      await settle();
      expect(backend.lockedDiscardBlank).not.toHaveBeenCalled();
      expect(backend.lockedDelete).not.toHaveBeenCalled();
    }
  });

  it("says for some seconds that a text was copied, each time anew", async () => {
    const { area: made } = await shown();
    await made.copy("words");
    await vi.advanceTimersByTimeAsync(COPIED_MS - 1);
    await made.copy("more words");
    await vi.advanceTimersByTimeAsync(COPIED_MS - 1);
    expect(made.get().told).toBe("copied");
    await vi.advanceTimersByTimeAsync(1);
    expect(made.get().told).toBeNull();
    // Another line that came meanwhile stays.
    await made.copy("words");
    made.imagesRefused();
    await vi.advanceTimersByTimeAsync(COPIED_MS);
    expect(made.get().told).toBe("noImages");
  });

  it("leaves no empty note behind", async () => {
    const { backend, area: made } = await shown();
    backend.lockedOpen.mockResolvedValue(note({ id: COPY_ID, title: "Untitled", text: "" }));
    await made.create("Untitled", "mint");
    await made.closeNote();
    expect(backend.lockedDiscardBlank.mock.calls).toEqual([[7, COPY_ID]]);
    // Leaving the page does the same.
    await made.create("Untitled", "mint");
    made.hide();
    await settle();
    expect(backend.lockedDiscardBlank).toHaveBeenCalledTimes(2);
    expect(backend.lockedDelete).not.toHaveBeenCalled();
    expect(backend.lockedPurge).not.toHaveBeenCalled();
  });

  it.each(["close", "leave"])("removes nothing with another PC's text in it: %s", async (how) => {
    const { backend, area: made } = await shown();
    const fresh = note({ id: COPY_ID, title: "Untitled", text: "" });
    backend.lockedOpen.mockResolvedValueOnce(fresh);
    backend.lockedList.mockResolvedValue(listOf(row({ id: COPY_ID, updated: 5 })));
    await made.create("Untitled", "mint");
    backend.lockedOpen.mockResolvedValueOnce({ ...fresh, opening: 2, text: "theirs" });
    backend.lockedList.mockResolvedValue(listOf(row({ id: COPY_ID, updated: 6 })));
    await made.refresh();
    expect(made.text()).toBe("theirs");
    if (how === "close") await made.closeNote();
    else made.hide();
    await settle();
    expect(backend.lockedDiscardBlank).not.toHaveBeenCalled();
    expect(backend.lockedDelete).not.toHaveBeenCalled();
    expect(backend.lockedPurge).not.toHaveBeenCalled();
  });
});

describe("locking a private note", () => {
  const target = { folder: { path: null }, id: "plain", title: "Errands", reminders: false };

  it("waits for the notes to open, asks, and closes the private note first", async () => {
    const { backend, area: made, plain } = await shown(closed());
    made.aim(target);
    expect(made.get().ask).toBeNull();
    backend.now.status = opened();
    await made.unlockCode(null, "typed");
    expect(made.get().ask).toEqual({ is: "lock", target });
    expect(backend.lockedLockNote).not.toHaveBeenCalled();
    await made.lockNote(target.folder, target.id);
    expect(plain.releasePlain).toHaveBeenCalledWith(target.folder, target.id);
    expect(backend.lockedLockNote).toHaveBeenCalledWith(7, target.folder, target.id);
    expect(plain.onPlainChanged).toHaveBeenCalled();
  });

  it("does nothing while its text cannot be saved", async () => {
    const { backend, area: made, plain } = await shown();
    plain.releasePlain.mockResolvedValueOnce(false);
    await made.lockNote(target.folder, target.id);
    expect(backend.lockedLockNote).not.toHaveBeenCalled();
    expect(made.get().problem).toBe("not-saved");
  });
});

describe("the places", () => {
  it("hides an unknown empty one and keeps a former one in sight", () => {
    const status = closed({
      vaults: [
        vault({ vault: "stray", trust: "unknown", notes: 0 }),
        vault({ vault: FORMER, trust: "read-only", notes: 7 }),
        vault(),
      ],
    });
    expect(placesToOpen(status).map((row) => row.vault)).toEqual([HOME, FORMER]);
    expect(notesElsewhere(status)).toBe(7);
  });

  it("allows no writing in a former one, nor beside a changed access file", () => {
    const former = [vault({ vault: FORMER, trust: "read-only" })];
    expect(writableHere(opened())).toBe(true);
    expect(writableHere(closed())).toBe(false);
    expect(writableHere(opened({ open: FORMER, vaults: former }))).toBe(false);
    expect(writableHere(opened({ news: news({ vaultFileChanged: true }) }))).toBe(false);
  });

  it("knows a folder that is only away", () => {
    expect(folderMissing(null)).toBe(false);
    expect(folderMissing(closed())).toBe(false);
    expect(folderMissing(closed({ vaults: [vault({ state: "missing" })] }))).toBe(true);
    expect(folderMissing(closed({ home: { is: "trouble", code: "no-vault" } }))).toBe(true);
    expect(folderMissing(closed({ home: { is: "trouble", code: "damaged" } }))).toBe(false);
  });
});

it("knows whether reminders end with a note", () => {
  expect(hasReminders("Errands\n- [ ] pay the bill @2027-01-02")).toBe(true);
  expect(hasReminders("- [x] pay the bill @2027-01-02")).toBe(false);
  expect(hasReminders("- [ ] no date")).toBe(false);
});

describe("a place set up on another PC", () => {
  const synced = (notes = 0) =>
    closed({
      home: { is: "none" },
      vaults: [vault({ vault: FORMER, trust: "unknown", notes, device: false })],
      notes,
    });

  it("is offered to open before anything new is set up, also while it is empty", async () => {
    const { area: made } = await shown(synced());
    expect(setUpElsewhere(synced())).toBe(true);
    expect(placesToOpen(synced()).map((row) => row.vault)).toEqual([FORMER]);
    expect(lockedScreen(made.get())).toBe("unlock");
    expect(setUpElsewhere(none())).toBe(false);
    expect(setUpElsewhere(closed())).toBe(false);
  });
});

describe("giving up a move", () => {
  const under = (way: "lock" | "unlock", place: string) =>
    opened({
      news: news({
        moves: {
          ...news().moves,
          open: [
            {
              journal: "one",
              way,
              scope: "general",
              note: "plain",
              locked: NOTE_ID,
              vault: place,
              outcome: { is: "waiting" },
            },
          ],
        },
      }),
    });

  it.each([
    ["unlock", FORMER, "gaveUpFormer"],
    ["unlock", HOME, "gaveUpHere"],
    ["lock", FORMER, null],
  ] as const)("says where the note may be: %s, %s", async (way, place, told) => {
    const { backend, area: made } = await shown(under(way, place));
    made.askGiveUp("one");
    expect(made.get().ask).toEqual({ is: "giveUp", journal: "one", left: told });
    backend.now.status = opened();
    await made.giveUp("one");
    expect(backend.lockedDiscard).toHaveBeenCalledWith("one");
    expect(made.get().told).toBe(told);
  });
});
