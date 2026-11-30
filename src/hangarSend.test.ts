import { describe, expect, it } from "vitest";

import {
  HANGAR_SEND_FAILURES,
  HANGAR_SESSION_STATES,
  HANGAR_UNAVAILABLE,
  type HangarSession,
} from "./api";
import { DICTIONARIES } from "./allDictionaries";
import {
  canRetry,
  HANGAR_STATE_TEXTS,
  HANGAR_UNAVAILABLE_TEXTS,
  isWaiting,
  sendErrorText,
  sendResultText,
  sessionLabel,
  withWaiting,
} from "./hangarSend";
import { LANGUAGES, translate, type MessageKey } from "./i18n";

const session: HangarSession = {
  id: 7,
  title: "Fix the login",
  program: "claude",
  folderName: "atlas-web",
  state: "working",
  active: true,
};

describe("Send to Hangar: what a session row shows", () => {
  it("names a session by its title, its program and folder beside it", () => {
    expect(sessionLabel(session)).toEqual({
      name: "Fix the login",
      program: "claude",
      folder: "atlas-web",
    });
  });

  it("goes by the program without a title and never says the program twice", () => {
    expect(sessionLabel({ ...session, title: "  " })).toEqual({
      name: "claude",
      program: null,
      folder: "atlas-web",
    });
    expect(sessionLabel({ ...session, title: "Claude", folderName: null })).toEqual({
      name: "Claude",
      program: null,
      folder: null,
    });
  });

  it("has a short word for every state, in every language", () => {
    for (const state of HANGAR_SESSION_STATES) {
      for (const language of LANGUAGES) {
        expect(DICTIONARIES[language][HANGAR_STATE_TEXTS[state]].trim()).not.toBe("");
      }
    }
    expect(translate("de", HANGAR_STATE_TEXTS.working)).toBe("arbeitet");
    expect(translate("de", HANGAR_STATE_TEXTS.waiting)).toBe("wartet auf dich");
    expect(translate("de", HANGAR_STATE_TEXTS.idle)).toBe("bereit");
    expect(translate("de", HANGAR_STATE_TEXTS.starting)).toBe("startet");
  });
});

describe("Send to Hangar: the sentences", () => {
  it("say why there is no list, and offer to ask again unless Hangar is not installed", () => {
    for (const status of HANGAR_UNAVAILABLE) {
      expect(HANGAR_UNAVAILABLE_TEXTS[status]).toMatch(/^hangar\./);
      expect(canRetry(status)).toBe(status !== "not-installed");
    }
    expect(translate("de", HANGAR_UNAVAILABLE_TEXTS.unreachable)).toBe(
      "Hangar ist gerade nicht erreichbar. Starte Hangar und versuch es noch einmal.",
    );
  });

  it("are none for a note that waits now, and one for every failure", () => {
    expect(sendResultText({ result: "waiting" })).toBeNull();
    const keys = new Set<MessageKey>();
    for (const result of HANGAR_SEND_FAILURES) {
      const text = sendResultText({ result });
      expect(text, result).not.toBeNull();
      if (text !== null) keys.add(text.key);
    }
    // Each failure has its own sentence.
    expect(keys.size).toBe(HANGAR_SEND_FAILURES.length);
  });

  it("give the counts of a note that is too long, never cutting it short", () => {
    const text = sendResultText({ result: "too-long", chars: 8123, max: 8000 });
    expect(text).toEqual({ key: "hangar.tooLong", params: { chars: 8123, max: 8000 } });
    expect(text && translate("de", text.key, text.params)).toBe(
      "Die Notiz hat 8123 Zeichen, Hangar nimmt höchstens 8000. Kürze sie, dann klappt es.",
    );
    for (const language of LANGUAGES) {
      expect(DICTIONARIES[language]["hangar.tooLong"]).toMatch(/\{chars\}.*\{max\}/);
    }
  });

  it("say a failed command plainly: its own sentence, or a general one", () => {
    expect(sendErrorText("not-allowed")).toEqual({ key: "error.notAllowed" });
    expect(sendErrorText("io")).toEqual({ key: "storage.io" });
    // A sticky note that could not save first: nothing was sent, and the text is still there.
    expect(sendErrorText("not-saved")).toEqual({ key: "notes.notSaved" });
    expect(sendErrorText(new Error("boom"))).toEqual({ key: "error.failed" });
  });
});

describe("Send to Hangar: which notes wait", () => {
  const waiting = [{ folderKey: "general", id: "a" }];

  it("knows a note by its folder key and id", () => {
    expect(isWaiting(waiting, "general", "a")).toBe(true);
    expect(isWaiting(waiting, "general", "b")).toBe(false);
    expect(isWaiting(waiting, "0123", "a")).toBe(false);
    expect(isWaiting(waiting, null, "a")).toBe(false);
    expect(isWaiting(waiting, "general", null)).toBe(false);
  });

  it("adds a note once", () => {
    expect(withWaiting(waiting, { folderKey: "general", id: "a" })).toBe(waiting);
    expect(withWaiting(waiting, { folderKey: "general", id: "b" })).toEqual([
      ...waiting,
      { folderKey: "general", id: "b" },
    ]);
  });
});
