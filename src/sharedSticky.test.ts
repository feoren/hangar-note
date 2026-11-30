// Shared notes on the desktop and sent to Hangar (ADR 0021 and 0022, "Sticky notes and sending"):
// what a shared sticky note reads, what it shows for each state of its vault, and Hangar's
// question before a team note under an old key goes out (ADR 0002, condition 1).

import { describe, expect, it } from "vitest";

import { parseHangarSendResult } from "./api";
import { DICTIONARIES } from "./allDictionaries";
import { sendResultText } from "./hangarSend";
import { LANGUAGES } from "./i18n";
import {
  oldKeyQuestion,
  parseSharedRows,
  parseStickyLook,
  parseStickyNote,
  stickyAsksOnFocus,
  stickyBody,
  stickyLetsGo,
  viewOfError,
  viewOfStatus,
  type SharedView,
} from "./sharedNotes";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const KEY = "0123456789abcdef0123456789abcdef";
const V1 = "a".repeat(64);

const OPEN: SharedView = viewOfStatus({
  state: "unlocked",
  uncommitted: 0,
  ignored: false,
  unreadable: 0,
  resolved: [],
});
const TEAM_OPEN: SharedView = viewOfStatus({
  state: "teamUnlocked",
  save: "renewing",
  uncommitted: 0,
  ignored: false,
  unreadable: 0,
  resolved: [],
});

describe("Hangar's question before an old key", () => {
  it("asks only for a note under an old key, with Hangar's words", () => {
    expect(oldKeyQuestion(false, "send")).toBeNull();
    expect(oldKeyQuestion(false, "move")).toBeNull();
    expect(oldKeyQuestion(true, "send")).toEqual({
      text: "sharedNotes.oldKeySend",
      confirm: "sharedNotes.sendAnyway",
    });
    expect(oldKeyQuestion(true, "move")).toEqual({
      text: "sharedNotes.oldKeyMove",
      confirm: "sharedNotes.moveAnyway",
    });
  });

  it("has the question in every language, in Hangar's English", () => {
    for (const language of LANGUAGES) {
      const words = DICTIONARIES[language];
      expect(words["sharedNotes.oldKeySend"].trim(), language).not.toBe("");
      expect(words["sharedNotes.sendAnyway"].trim(), language).not.toBe("");
    }
    expect(DICTIONARIES.en["sharedNotes.oldKeySend"]).toBe(
      "This note was written with an old key, so its origin is uncertain. Check it before you send it.",
    );
    expect(DICTIONARIES.de["sharedNotes.sendAnyway"]).toBe("Trotzdem senden");
  });

  it("reads the backend's refusal to send without the person's word and says why", () => {
    const answer = parseHangarSendResult({ result: "old-key" });
    expect(answer).toEqual({ result: "old-key" });
    expect(sendResultText(answer)).toEqual({ key: "sharedNotes.oldKeySend" });
    // An unknown answer never counts as sent.
    expect(parseHangarSendResult({ result: "maybe" })).toEqual({ result: "refused" });
  });
});

describe("a shared note on the desktop", () => {
  it("marks a row on the desktop only when the backend says so", () => {
    const row = { id: ID, title: "Plan", createdAt: 1, updatedAt: 2, oldKey: false, color: "sky" };
    expect(parseSharedRows([{ ...row, onDesktop: true }])[0]?.onDesktop).toBe(true);
    expect(parseSharedRows([row])[0]?.onDesktop).toBe(false);
    expect(parseSharedRows([{ ...row, onDesktop: "yes" }])[0]?.onDesktop).toBe(false);
  });

  it("reads its note, scope key and look, never anything else", () => {
    const note = { id: ID, title: "Plan", text: "Hi", version: V1, createdAt: 1, updatedAt: 2 };
    const read = {
      folderKey: KEY,
      note: { ...note, oldKey: true },
      color: "mint",
      onTop: true,
      seeThrough: false,
      path: "C:/secret",
    };
    const parsed = parseStickyNote(read);
    expect(parsed).toEqual({
      folderKey: KEY,
      note: { ...note, oldKey: true },
      look: { color: "mint", onTop: true, seeThrough: false },
    });
    expect(JSON.stringify(parsed)).not.toContain("secret");
    expect(parseStickyNote({ ...read, folderKey: "general" })).toBeNull();
    expect(parseStickyNote({ ...read, color: "neon" })).toBeNull();
    expect(parseStickyNote({ ...read, note: { ...note, version: "x" } })).toBeNull();
    expect(parseStickyLook({ color: "rose", onTop: false, seeThrough: true })).toEqual({
      color: "rose",
      onTop: false,
      seeThrough: true,
    });
    expect(parseStickyLook({ color: "rose", onTop: 1, seeThrough: true })).toBeNull();
  });

  it("shows its text while the vault is open and one calm line otherwise", () => {
    expect(stickyBody(OPEN, false, false)).toEqual({ kind: "text" });
    expect(stickyBody(TEAM_OPEN, false, false)).toEqual({ kind: "text" });
    expect(stickyBody({ kind: "loading" }, false, false)).toEqual({ kind: "loading" });
    // Locked: a line instead of the text, and no "Enter code" here (that is the notes area's,
    // which "All notes" opens).
    expect(stickyBody({ kind: "locked" }, false, false)).toEqual({
      kind: "line",
      line: { text: "sharedNotes.lockedLine", action: "hub" },
      withText: false,
    });
    // A team's notes without Hangar: Hangar's calm sentence.
    expect(stickyBody(viewOfError("hangar-not-running"), false, false)).toEqual({
      kind: "line",
      line: { text: "sharedNotes.teamStartHangar", action: null },
      withText: false,
    });
    // Hangar busy keeps its "Try again".
    expect(stickyBody({ kind: "team", reason: "hangarBusy" }, false, false)).toEqual({
      kind: "line",
      line: { text: "sharedNotes.teamHangarBusy", action: "retry" },
      withText: false,
    });
    // No longer a repository's notes: a line too, never an empty window.
    const hidden = stickyBody({ kind: "hidden" }, false, false);
    expect(hidden.kind).toBe("line");
    // Turning on is not the sticky note's: the way to the notes area instead.
    expect(stickyBody({ kind: "off" }, false, false)).toMatchObject({
      line: { action: "hub" },
    });
    // A line the notes area could not help with either keeps no button.
    expect(stickyBody({ kind: "damaged" }, false, false)).toMatchObject({
      line: { action: null },
    });
  });

  it("never hides text that waits for its save", () => {
    expect(stickyBody({ kind: "locked" }, false, true)).toMatchObject({
      kind: "line",
      withText: true,
    });
    expect(stickyBody({ kind: "team", reason: "hangarNotRunning" }, false, true)).toMatchObject({
      withText: true,
    });
    expect(stickyBody({ kind: "loading" }, false, true)).toEqual({ kind: "text" });
    // Deleted elsewhere: says so, and keeps typed text to be copied.
    expect(stickyBody(OPEN, true, true)).toEqual({
      kind: "line",
      line: { text: "sharedNotes.errorNotFound", action: null },
      withText: true,
    });
    expect(stickyBody(OPEN, true, false)).toMatchObject({ withText: false });
  });

  it("lets go of its text only when the vault does not open and nothing waits", () => {
    expect(stickyLetsGo({ kind: "locked" }, false)).toBe(true);
    expect(stickyLetsGo({ kind: "team", reason: "hangarNotRunning" }, false)).toBe(true);
    expect(stickyLetsGo({ kind: "locked" }, true)).toBe(false);
    expect(stickyLetsGo(OPEN, false)).toBe(false);
    expect(stickyLetsGo({ kind: "loading" }, false)).toBe(false);
  });

  it("asks for its state on the focus while it shows a line or a team's note", () => {
    expect(stickyAsksOnFocus(OPEN)).toBe(false);
    expect(stickyAsksOnFocus(TEAM_OPEN)).toBe(true);
    expect(stickyAsksOnFocus({ kind: "locked" })).toBe(true);
    expect(stickyAsksOnFocus({ kind: "team", reason: "hangarNotRunning" })).toBe(true);
  });
});
