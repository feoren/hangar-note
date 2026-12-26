import { describe, expect, it } from "vitest";

import { keyList, type KeyListModel } from "./KeysDialog";
import { dictationKeyName } from "./shortcuts";

const model: KeyListModel = {
  t: (key) => key,
  quickKeys: "Ctrl+Alt+N",
  newNoteShortcut: undefined,
  newNoteShortcutState: undefined,
  quickSearchShortcut: undefined,
  quickSearchShortcutState: undefined,
  clipboardNoteShortcut: undefined,
  clipboardNoteShortcutState: undefined,
  screenClipShortcut: undefined,
  screenClipShortcutState: undefined,
  inboxShortcut: undefined,
  inboxShortcutState: undefined,
};

const dictationEntries = (entries: ReturnType<typeof keyList>) =>
  entries.filter(({ label }) => label === "dictation.button");

describe("the keys of a long note (ADR 0063)", () => {
  it("lists the focus mode and folding", () => {
    const labels = keyList(model).map(({ label }) => label);
    expect(labels).toEqual(expect.arrayContaining(["focus.mode", "section.toggle"]));
  });
});

describe("the keys of notes side by side (ADR 0071)", () => {
  it("lists opening beside, going from pane to pane and showing one large", () => {
    const labels = keyList(model).map(({ label }) => label);
    expect(labels).toEqual(
      expect.arrayContaining(["panes.beside", "panes.next", "panes.largeKey"]),
    );
  });
});

describe("the dictation key in the list of shortcuts (ADR 0049)", () => {
  it("is left out while dictation is off", () => {
    expect(dictationEntries(keyList(model))).toEqual([]);
  });

  it("names the chosen key while dictation is on", () => {
    expect(dictationEntries(keyList(model, "controlRight"))).toEqual([
      { keys: dictationKeyName("controlRight", model.t), label: "dictation.button" },
    ]);
  });
});
