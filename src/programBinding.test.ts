import { describe, expect, it } from "vitest";

import { parseHiddenStickies, parseOpenPrograms } from "./api";

describe("a note pinned to a program (ADR 0052)", () => {
  it("reads the backend's answers field by field", () => {
    expect(parseOpenPrograms([{ file: "a.exe", name: "A" }, { file: "b.exe" }])).toEqual([
      { file: "a.exe", name: "A" },
    ]);
    expect(
      parseHiddenStickies([
        { folderKey: "general", id: "1", program: "excel" },
        { folderKey: "general", id: "2", program: 3 },
        { id: "3" },
      ]),
    ).toEqual([
      { folderKey: "general", id: "1", program: "excel" },
      { folderKey: "general", id: "2" },
    ]);
  });
});
