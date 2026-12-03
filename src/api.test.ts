import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import {
  parseHangarSendResult,
  parseHangarSessions,
  parseHangarWaiting,
  parseHiddenStickies,
  STORAGE_ERRORS,
  STORAGE_ERROR_TEXTS,
  storageError,
  storageErrorText,
} from "./api";
import { DICTIONARIES } from "./allDictionaries";
import { LANGUAGES, translate } from "./i18n";

describe("storage errors", () => {
  it("are the backend's fixed codes and nothing else", () => {
    const fsio = readFileSync(
      join(import.meta.dirname, "..", "crates", "hangar-note-core", "src", "fsio.rs"),
      "utf8",
    );
    const backend = Array.from(fsio.matchAll(/Self::\w+ => "([a-z-]+)",/g), (m) => m[1]);
    expect([...STORAGE_ERRORS].sort()).toEqual([...backend].sort());
    for (const code of STORAGE_ERRORS) {
      expect(storageError(code)).toBe(code);
    }
    for (const other of ["read-only", "not-saved", "on-desktop", "Note not found", "", null, 5]) {
      expect(storageError(other)).toBeNull();
      expect(storageErrorText(other)).toBeNull();
    }
    expect(storageError(new Error("denied"))).toBeNull();
  });

  it("each get one plain sentence in every language", () => {
    for (const code of STORAGE_ERRORS) {
      const key = storageErrorText(code);
      expect(key).toBe(STORAGE_ERROR_TEXTS[code]);
      if (key === null) continue;
      for (const language of LANGUAGES) {
        const text = DICTIONARIES[language][key];
        expect(text.trim(), `${language} ${code}`).not.toBe("");
        // Never a placeholder for the OS text or a path, and never the bare code.
        expect(text, `${language} ${code}`).not.toMatch(/\{\w+\}/);
        expect(text, `${language} ${code}`).not.toBe(code);
      }
    }
  });

  it("read as agreed in German", () => {
    expect(translate("de", "storage.denied")).toBe(
      "Hangar Note darf diese Datei nicht ändern. Ist sie schreibgeschützt?",
    );
    expect(translate("de", "storage.diskFull")).toBe("Die Festplatte ist voll.");
    expect(translate("de", "storage.io")).toBe(
      "Speichern hat nicht geklappt. Versuch es gleich noch einmal.",
    );
    expect(translate("en", "storage.notFound")).toBe("The file is gone. Was it moved or deleted?");
  });
});

describe("Send to Hangar: the backend's answers", () => {
  const session = {
    id: 7,
    title: "Fix the login",
    program: "claude",
    folderName: "atlas-web",
    state: "waiting",
    active: true,
  };

  it("keep the sessions with every field usable, in the backend's order", () => {
    expect(
      parseHangarSessions({
        status: "ok",
        sessions: [
          session,
          { ...session, id: 8, folderName: null, active: false, state: "idle" },
          { ...session, id: 9, folderName: undefined, active: "yes", state: "working" },
        ],
      }),
    ).toEqual({
      status: "ok",
      sessions: [
        session,
        { ...session, id: 8, folderName: null, active: false, state: "idle" },
        { ...session, id: 9, folderName: null, active: false, state: "working" },
      ],
    });
  });

  it("leave out a session with a field missing or malformed, and a second one of an id", () => {
    const bad = [
      { ...session, id: -1 },
      { ...session, id: 1.5 },
      { ...session, id: "7" },
      { ...session, title: 5 },
      { ...session, program: null },
      { ...session, folderName: 3 },
      { ...session, state: "sleeping" },
      "session",
      null,
    ];
    expect(parseHangarSessions({ status: "ok", sessions: [...bad, session, session] })).toEqual({
      status: "ok",
      sessions: [session],
    });
    // An empty folder name reads as none.
    const blank = parseHangarSessions({
      status: "ok",
      sessions: [{ ...session, folderName: " " }],
    });
    expect(blank.status === "ok" && blank.sessions[0]?.folderName).toBeNull();
  });

  it("read why there is no list, and anything unknown as refused", () => {
    for (const status of ["not-installed", "unreachable", "busy", "not-delivered", "refused"]) {
      expect(parseHangarSessions({ status })).toEqual({ status });
    }
    for (const value of [null, "ok", [], { status: "later" }, { status: "ok", sessions: {} }]) {
      expect(parseHangarSessions(value)).toEqual({ status: "refused" });
    }
  });

  it("read a send's result, too-long only with both counts", () => {
    expect(parseHangarSendResult({ result: "waiting" })).toEqual({ result: "waiting" });
    expect(parseHangarSendResult({ result: "too-long", chars: 8123, max: 8000 })).toEqual({
      result: "too-long",
      chars: 8123,
      max: 8000,
    });
    for (const result of [
      "empty",
      "not-installed",
      "unreachable",
      "busy",
      "not-delivered",
      "gone",
      "queue-full",
      "refused",
    ]) {
      expect(parseHangarSendResult({ result })).toEqual({ result });
    }
    for (const value of [
      null,
      "waiting",
      { result: "sent" },
      { result: "too-long" },
      { result: "too-long", chars: "8123", max: 8000 },
      { result: "too-long", chars: 8123, max: 0 },
    ]) {
      expect(parseHangarSendResult(value)).toEqual({ result: "refused" });
    }
  });

  it("keep only waiting notes with a folder key and an id", () => {
    expect(
      parseHangarWaiting([
        { folderKey: "general", id: "a" },
        { folderKey: "", id: "b" },
        { folderKey: "general" },
        { id: "c" },
        "general/a",
      ]),
    ).toEqual([{ folderKey: "general", id: "a" }]);
    expect(parseHangarWaiting({ folderKey: "general", id: "a" })).toEqual([]);
  });

  it("keep only hidden sticky notes with a folder key and an id (ADR 0028)", () => {
    expect(
      parseHiddenStickies([
        { folderKey: "0123456789abcdef0123456789abcdef", id: "a" },
        { folderKey: "0123456789abcdef0123456789abcdef", id: "" },
        { id: "b" },
        null,
      ]),
    ).toEqual([{ folderKey: "0123456789abcdef0123456789abcdef", id: "a" }]);
    expect(parseHiddenStickies(undefined)).toEqual([]);
  });
});
