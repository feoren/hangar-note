import { describe, expect, it } from "vitest";

import bulkCommand from "../crates/hangar-note-core/src/service/bulk.rs?raw";
import { MAX_BULK_NOTES } from "./api";
import {
  BULK_CHUNK,
  allOf,
  appliedTo,
  archiveAvailable,
  batchOutcome,
  bulkTargets,
  categoryTarget,
  contextKey,
  doneKey,
  extended,
  isSelected,
  NO_SELECTION,
  nextFocusAfterRemoval,
  only,
  pinTarget,
  pruned,
  ranged,
  progressAt,
  runChunks,
  selectionCount,
  toggled,
  uniformColor,
  type PlanRow,
} from "./selection";

const order = ["a", "b", "c", "d", "e"];
const keys = (selection: { keys: ReadonlySet<string> }) => [...selection.keys].sort();

describe("toggled", () => {
  it("adds a note and takes it out again, and the clicked note becomes the anchor", () => {
    const one = toggled(NO_SELECTION, "b");
    expect(keys(one)).toEqual(["b"]);
    expect(one.anchor).toBe("b");
    const two = toggled(one, "d");
    expect(keys(two)).toEqual(["b", "d"]);
    expect(two.anchor).toBe("d");
    const back = toggled(two, "b");
    expect(keys(back)).toEqual(["d"]);
    expect(back.anchor).toBe("b");
  });

  it("does not change the selection it was given", () => {
    const before = toggled(NO_SELECTION, "a");
    toggled(before, "b");
    expect(keys(before)).toEqual(["a"]);
    expect(keys(NO_SELECTION)).toEqual([]);
  });
});

describe("ranged (Shift+click)", () => {
  it("selects the rows from the anchor to the clicked one, either way round", () => {
    const start = toggled(NO_SELECTION, "b");
    expect(keys(ranged(start, order, "d", false))).toEqual(["b", "c", "d"]);
    expect(keys(ranged(toggled(NO_SELECTION, "d"), order, "b", false))).toEqual(["b", "c", "d"]);
  });

  it("keeps the anchor, so a second Shift+click moves the end of the range", () => {
    const first = ranged(toggled(NO_SELECTION, "b"), order, "e", false);
    expect(first.anchor).toBe("b");
    expect(keys(ranged(first, order, "c", false))).toEqual(["b", "c"]);
  });

  it("replaces what was selected, unless the range is added (Ctrl+Shift+click)", () => {
    const start = toggled(toggled(NO_SELECTION, "a"), "c");
    expect(keys(ranged(start, order, "e", false))).toEqual(["c", "d", "e"]);
    expect(keys(ranged(start, order, "e", true))).toEqual(["a", "c", "d", "e"]);
  });

  it("selects only the clicked row without an anchor, or with one that is gone", () => {
    expect(keys(ranged(NO_SELECTION, order, "c", false))).toEqual(["c"]);
    expect(ranged(NO_SELECTION, order, "c", false).anchor).toBe("c");
    const stale = { keys: new Set(["zz"]), anchor: "zz" };
    expect(keys(ranged(stale, order, "c", false))).toEqual(["c"]);
  });

  it("ignores a target that is not in the list", () => {
    const start = toggled(NO_SELECTION, "b");
    expect(ranged(start, order, "nope", false)).toBe(start);
  });
});

describe("extended (Shift+arrow)", () => {
  it("starts at the focused row and follows the arrow", () => {
    const down = extended(NO_SELECTION, order, "b", "c");
    expect(keys(down)).toEqual(["b", "c"]);
    expect(down.anchor).toBe("b");
    const more = extended(down, order, "c", "d");
    expect(keys(more)).toEqual(["b", "c", "d"]);
  });

  it("shrinks again when the arrow goes back towards the anchor", () => {
    const wide = extended(extended(NO_SELECTION, order, "b", "c"), order, "c", "d");
    expect(keys(extended(wide, order, "d", "c"))).toEqual(["b", "c"]);
    expect(keys(extended(wide, order, "d", "a"))).toEqual(["a", "b"]);
  });

  it("uses the anchor of an earlier click rather than the focus", () => {
    const start = toggled(NO_SELECTION, "e");
    expect(keys(extended(start, order, "a", "b"))).toEqual(["b", "c", "d", "e"]);
  });

  it("selects the target alone when it cannot place the range", () => {
    expect(keys(extended(NO_SELECTION, order, "zz", "c"))).toEqual(["c"]);
    expect(extended(NO_SELECTION, order, "b", "zz")).toBe(NO_SELECTION);
  });
});

describe("allOf, pruned, only", () => {
  it("selects every row shown, anchored at the first", () => {
    const all = allOf(order);
    expect(keys(all)).toEqual(order);
    expect(all.anchor).toBe("a");
    expect(allOf([])).toBe(NO_SELECTION);
  });

  it("keeps only notes that are still there and returns the same object when none went", () => {
    const selection = toggled(toggled(NO_SELECTION, "b"), "d");
    expect(pruned(selection, order)).toBe(selection);
    const left = pruned(selection, ["a", "b", "c"]);
    expect(keys(left)).toEqual(["b"]);
    expect(left.anchor).toBeNull();
    expect(pruned(NO_SELECTION, [])).toBe(NO_SELECTION);
    expect(pruned(selection, [])).toBe(NO_SELECTION);
  });

  it("builds a selection of given keys", () => {
    expect(keys(only(["c", "a"]))).toEqual(["a", "c"]);
    expect(only([])).toBe(NO_SELECTION);
  });

  it("counts and tells whether a note is in it", () => {
    const selection = only(["a", "b"]);
    expect(selectionCount(selection)).toBe(2);
    expect(isSelected(selection, "a")).toBe(true);
    expect(isSelected(selection, "c")).toBe(false);
  });
});

describe("contextKey", () => {
  const base = {
    view: "browse",
    scope: "all",
    query: "",
    colors: new Set<string>(),
    categories: new Set<string>(),
  };

  it("is the same for the same place, whatever order the filters were chosen in", () => {
    expect(contextKey({ ...base, colors: new Set(["sky", "mint"]) })).toBe(
      contextKey({ ...base, colors: new Set(["mint", "sky"]) }),
    );
  });

  it("changes with the view, the scope, the search and each filter", () => {
    const here = contextKey(base);
    expect(contextKey({ ...base, view: "trash" })).not.toBe(here);
    expect(contextKey({ ...base, scope: "general" })).not.toBe(here);
    expect(contextKey({ ...base, query: "milk" })).not.toBe(here);
    expect(contextKey({ ...base, colors: new Set(["sky"]) })).not.toBe(here);
    expect(contextKey({ ...base, categories: new Set(["c1"]) })).not.toBe(here);
  });

  it("does not mix a search with a color of the same letters", () => {
    expect(contextKey({ ...base, query: "sky" })).not.toBe(
      contextKey({ ...base, colors: new Set(["sky"]) }),
    );
  });
});

describe("nextFocusAfterRemoval", () => {
  it("names the row after the last removed one, else the one before the first", () => {
    expect(nextFocusAfterRemoval(order, new Set(["b", "c"]))).toBe("d");
    expect(nextFocusAfterRemoval(order, new Set(["d", "e"]))).toBe("c");
    expect(nextFocusAfterRemoval(order, new Set(["a", "c"]))).toBe("d");
  });

  it("names none when nothing is left or nothing was removed", () => {
    expect(nextFocusAfterRemoval(order, new Set(order))).toBeNull();
    expect(nextFocusAfterRemoval(order, new Set())).toBeNull();
    expect(nextFocusAfterRemoval([], new Set(["a"]))).toBeNull();
  });
});

function plan(extra: Partial<PlanRow & { id: string }> = {}): PlanRow & { id: string } {
  return { id: "x", color: "mint", pinned: false, archived: false, categories: [], ...extra };
}

describe("what an action changes", () => {
  it("leaves out the notes that have the color already", () => {
    const rows = [
      plan({ id: "1", color: "sky" }),
      plan({ id: "2" }),
      plan({ id: "3", color: "sky" }),
    ];
    expect(bulkTargets({ kind: "color", color: "sky" }, rows).map((row) => row.id)).toEqual(["2"]);
    expect(bulkTargets({ kind: "color", color: "rose" }, rows)).toHaveLength(3);
  });

  it("pins the unpinned ones, unpins when all are pinned", () => {
    const mixed = [plan({ id: "1", pinned: true }), plan({ id: "2" })];
    expect(pinTarget(mixed)).toBe(true);
    expect(bulkTargets({ kind: "pin", pinned: true }, mixed).map((row) => row.id)).toEqual(["2"]);
    const all = [plan({ id: "1", pinned: true }), plan({ id: "2", pinned: true })];
    expect(pinTarget(all)).toBe(false);
    expect(bulkTargets({ kind: "pin", pinned: false }, all)).toHaveLength(2);
  });

  it("files into a category the notes that are not in it, takes out of it when all are", () => {
    const mixed = [plan({ id: "1", categories: ["c1"] }), plan({ id: "2" })];
    expect(categoryTarget(mixed, "c1")).toBe(true);
    expect(
      bulkTargets({ kind: "category", id: "c1", member: true }, mixed).map((row) => row.id),
    ).toEqual(["2"]);
    const all = [
      plan({ id: "1", categories: ["c1", "c2"] }),
      plan({ id: "2", categories: ["c1"] }),
    ];
    expect(categoryTarget(all, "c1")).toBe(false);
    expect(categoryTarget(all, "c2")).toBe(true);
    expect(
      bulkTargets({ kind: "category", id: "c1", member: false }, all).map((row) => row.id),
    ).toEqual(["1", "2"]);
  });

  it("archives only notes that are not archived; delete takes every one", () => {
    const rows = [plan({ id: "1", archived: true }), plan({ id: "2" })];
    expect(archiveAvailable(rows)).toBe(true);
    expect(bulkTargets({ kind: "archive" }, rows).map((row) => row.id)).toEqual(["2"]);
    expect(archiveAvailable([plan({ archived: true })])).toBe(false);
    expect(bulkTargets({ kind: "delete" }, rows)).toHaveLength(2);
  });

  it("names the one color of a selection, none for a mixed one", () => {
    expect(uniformColor([plan({ color: "sky" }), plan({ color: "sky" })])).toBe("sky");
    expect(uniformColor([plan({ color: "sky" }), plan({ color: "mint" })])).toBeNull();
    expect(uniformColor([])).toBeNull();
  });
});

describe("the size of a call", () => {
  it("stays within what the command takes, which the core and the window agree on", () => {
    const core = /const MAX_BULK_NOTES: usize = (\d+);/.exec(bulkCommand)?.[1];
    expect(Number(core)).toBe(MAX_BULK_NOTES);
    expect(BULK_CHUNK).toBeLessThanOrEqual(MAX_BULK_NOTES);
  });
});

describe("runChunks", () => {
  const none = (chunk: readonly string[]) => Promise.resolve(chunk.map(() => null));

  it("sends one chunk after the other, in order, and says how far it is", async () => {
    const log: string[] = [];
    const heard: number[] = [];
    const result = await runChunks(
      ["a", "b", "c"],
      async (chunk) => {
        log.push(`start ${chunk.join()}`);
        await Promise.resolve();
        log.push(`end ${chunk.join()}`);
        return chunk.map(() => null);
      },
      undefined,
      (done) => heard.push(done),
      2,
    );
    expect(log).toEqual(["start a,b", "end a,b", "start c", "end c"]);
    expect(heard).toEqual([2, 3]);
    expect(result.done).toEqual(["a", "b", "c"]);
    expect(result.failed).toEqual([]);
  });

  it("goes on after a note that fails and says which one and why", async () => {
    const result = await runChunks(["a", "b", "c"], (chunk) =>
      Promise.resolve(chunk.map((item) => (item === "b" ? "not-found" : null))),
    );
    expect(result.done).toEqual(["a", "c"]);
    expect(result.failed).toEqual([{ item: "b", error: "not-found" }]);
  });

  it("counts a call that fails altogether, and an answer too short, against its notes", async () => {
    const rejected = await runChunks(
      ["a", "b", "c"],
      (chunk) => (chunk.includes("c") ? Promise.reject(new Error("task")) : none(chunk)),
      undefined,
      undefined,
      2,
    );
    expect(rejected.done).toEqual(["a", "b"]);
    expect(rejected.failed).toEqual([{ item: "c", error: new Error("task") }]);
    const short = await runChunks(["a", "b"], () => Promise.resolve([null]));
    expect(short.done).toEqual(["a"]);
    expect(short.failed).toEqual([{ item: "b", error: "task" }]);
  });

  it("stops at an error that would hit every note, and counts the rest as unchanged", async () => {
    const seen: string[] = [];
    const result = await runChunks(
      ["a", "b", "c", "d"],
      (chunk) => {
        seen.push(...chunk);
        return Promise.resolve(chunk.map((item) => (item === "b" ? "read-only" : null)));
      },
      (error) => error === "read-only",
      undefined,
      2,
    );
    expect(seen).toEqual(["a", "b"]);
    expect(result.done).toEqual(["a"]);
    expect(result.failed.map((each) => each.item)).toEqual(["b", "c", "d"]);
    expect(result.failed.every((each) => each.error === "read-only")).toBe(true);
  });

  it("does nothing for nothing", async () => {
    const result = await runChunks([], () => Promise.reject(new Error("never")));
    expect(result).toEqual({ done: [], failed: [] });
  });
});

describe("progressAt", () => {
  it("is spoken at the start and then once per quarter", () => {
    let progress = progressAt(null, 0, 500);
    const spoken = [progress.spoken];
    for (let done = 50; done <= 500; done += 50) {
      progress = progressAt(progress, done, 500);
      if (progress.spoken !== spoken.at(-1)) spoken.push(progress.spoken);
    }
    expect(spoken).toEqual([0, 150, 250, 400, 500]);
  });
});

describe("batchOutcome", () => {
  it("tells all, some or none", () => {
    expect(batchOutcome({ done: [1, 2], failed: [] })).toBe("all");
    expect(batchOutcome({ done: [1], failed: [{ item: 2, error: "x" }] })).toBe("partial");
    expect(batchOutcome({ done: [], failed: [{ item: 1, error: "x" }] })).toBe("none");
    expect(batchOutcome({ done: [], failed: [] })).toBe("all");
  });
});

describe("doneKey", () => {
  it("names a text per action, the pin and the category by their direction", () => {
    expect(doneKey({ kind: "color", color: "sky" })).toBe("selection.done.color");
    expect(doneKey({ kind: "pin", pinned: true })).toBe("selection.done.pin");
    expect(doneKey({ kind: "pin", pinned: false })).toBe("selection.done.unpin");
    expect(doneKey({ kind: "category", id: "c", member: true })).toBe("selection.done.categoryAdd");
    expect(doneKey({ kind: "category", id: "c", member: false })).toBe(
      "selection.done.categoryRemove",
    );
    expect(doneKey({ kind: "archive" })).toBe("selection.done.archive");
    expect(doneKey({ kind: "delete" })).toBe("selection.done.delete");
  });
});

describe("appliedTo", () => {
  const row = {
    id: "1",
    color: "mint",
    pinned: false,
    archived: false,
    categories: ["c-a"],
  } as const;
  const plain = { ...row, categories: [...row.categories] };

  it("leaves a row as each action changes it, and a deleted one gone", () => {
    expect(appliedTo({ kind: "color", color: "rose" }, plain)?.color).toBe("rose");
    expect(appliedTo({ kind: "pin", pinned: true }, plain)?.pinned).toBe(true);
    expect(appliedTo({ kind: "archive" }, plain)?.archived).toBe(true);
    expect(appliedTo({ kind: "delete" }, plain)).toBeNull();
  });

  it("files a row in a category once and takes it out again", () => {
    const filed = appliedTo({ kind: "category", id: "c-b", member: true }, plain);
    expect(filed?.categories).toEqual(["c-a", "c-b"]);
    const again = filed && appliedTo({ kind: "category", id: "c-b", member: true }, filed);
    expect(again?.categories).toEqual(["c-a", "c-b"]);
    expect(appliedTo({ kind: "category", id: "c-a", member: false }, plain)?.categories).toEqual(
      [],
    );
    // The row it came from is not changed.
    expect(plain.categories).toEqual(["c-a"]);
  });
});
