import { describe, expect, it } from "vitest";

import { introOver, introShown, type IntroInputs } from "./introState";

const fresh: IntroInputs = { waits: true, ended: false, writable: true, notes: 0, archived: 0 };

describe("the introduction", () => {
  it("shows in the empty window of a new person", () => {
    expect(introShown(fresh, true)).toBe(true);
    expect(introOver(fresh)).toBe(false);
  });

  it.each<[string, Partial<IntroInputs>]>([
    ["known from earlier use", { waits: false }],
    ["skipped", { ended: true }],
    ["read-only", { writable: false }],
    ["not counted yet", { notes: undefined }],
    ["with notes", { notes: 2 }],
  ])("stays away: %s", (_, change) => {
    expect(introShown({ ...fresh, ...change }, true)).toBe(false);
  });

  it("stays away where the list is not empty or could not load", () => {
    expect(introShown(fresh, false)).toBe(false);
  });

  it("is over with the first note, an archived one too, but never by a read-only window", () => {
    expect(introOver({ ...fresh, notes: 1 })).toBe(true);
    expect(introOver({ ...fresh, archived: 1 })).toBe(true);
    expect(introOver({ ...fresh, notes: 1, writable: false })).toBe(false);
    expect(introOver({ ...fresh, notes: 1, waits: false })).toBe(false);
    expect(introOver({ ...fresh, notes: undefined })).toBe(false);
  });
});
