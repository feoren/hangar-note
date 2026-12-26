// @vitest-environment happy-dom
import { afterEach, describe, expect, it } from "vitest";

import { forgetPanes, NO_PANES, PANES_KEY, parsePanes, readPanes, writePanes } from "./panesStore";

const KEY = "0123456789abcdef0123456789abcdef";

describe("the stored arrangement", () => {
  it("comes back as it was", () => {
    const stored = {
      layout: "mainStack" as const,
      focus: 2,
      notes: [{ folderKey: "general", id: "a" }, null, { folderKey: KEY, id: "b" }],
      ratios: { mainStack: [0.7, 0.4] },
    };
    expect(parsePanes(JSON.stringify(stored))).toEqual(stored);
  });

  it("fits the notes to the zones of the layout", () => {
    const parsed = parsePanes(
      JSON.stringify({
        layout: "pair",
        focus: 7,
        notes: [{ folderKey: "general", id: "a" }, { folderKey: "general", id: "a" }, 3],
      }),
    );
    // Never the same note twice, never more notes than zones, the focus always in one of them.
    expect(parsed.notes).toEqual([{ folderKey: "general", id: "a" }, null]);
    expect(parsed.focus).toBe(0);
  });

  it("starts with one note for anything malformed", () => {
    for (const raw of [null, "", "{", "3", "[]", '{"layout":"grid"}', '{"layout":4}']) {
      expect(parsePanes(raw), String(raw)).toEqual(NO_PANES);
    }
    expect(
      parsePanes(
        JSON.stringify({ layout: "pair", notes: [{ folderKey: 1, id: "a" }, { id: "b" }] }),
      ).notes,
    ).toEqual([null, null]);
    expect(
      parsePanes(
        JSON.stringify({ layout: "pair", notes: [{ folderKey: "general", id: "x".repeat(201) }] }),
      ).notes,
    ).toEqual([null, null]);
  });
});

describe("the store of this window", () => {
  afterEach(forgetPanes);

  it("keeps folder keys and IDs only", () => {
    writePanes({
      layout: "pair",
      focus: 1,
      notes: [{ folderKey: "general", id: "a" }, null],
      ratios: {},
    });
    expect(readPanes().layout).toBe("pair");
    expect(JSON.parse(window.localStorage.getItem(PANES_KEY) ?? "null")).toEqual({
      layout: "pair",
      focus: 1,
      notes: [{ folderKey: "general", id: "a" }, null],
      ratios: {},
    });
  });
});
