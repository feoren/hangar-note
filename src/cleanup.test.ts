import { describe, expect, it } from "vitest";

import type { CleanupNote } from "./api";
import { cleanupFlags, cleanupKey, emptiedGroups, selectedNotes } from "./cleanup";

const note = (id: string, over: Partial<CleanupNote> = {}): CleanupNote => ({
  folderKey: "general",
  path: null,
  id,
  title: id,
  updatedAt: 0,
  opened: null,
  version: "v",
  color: "amber",
  preview: "",
  pinned: false,
  onDesktop: false,
  inbox: false,
  snooze: null,
  tasks: false,
  reminder: false,
  files: false,
  linked: false,
  ...over,
});

describe("the clean-up page", () => {
  it("names what makes a note matter", () => {
    expect(cleanupFlags(note("a"), "2027-01-01")).toEqual([]);
    expect(
      cleanupFlags(note("a", { pinned: true, linked: true, tasks: true }), "2027-01-01"),
    ).toEqual(["cleanup.flag.pinned", "cleanup.flag.tasks", "cleanup.flag.linked"]);
  });

  it("acts only on chosen notes that are still shown and not on the desktop", () => {
    const scan = {
      empty: [note("a"), note("b", { onDesktop: true })],
      duplicates: [[note("c"), note("d")]],
      old: [note("e")],
      cut: false,
      cancelled: false,
    };
    const chosen = new Set(["a", "b", "c", "gone"].map((id) => cleanupKey(note(id))));
    expect(selectedNotes(scan, chosen).map((each) => each.id)).toEqual(["a", "c"]);
    expect(selectedNotes(scan, new Set())).toEqual([]);
    expect(emptiedGroups(scan, chosen)).toBe(0);
    chosen.add(cleanupKey(note("d")));
    expect(emptiedGroups(scan, chosen)).toBe(1);
  });
});
