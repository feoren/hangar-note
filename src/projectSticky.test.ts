import { describe, expect, it } from "vitest";

import { isHiddenSticky } from "./projectSticky";

describe("isHiddenSticky (ADR 0028)", () => {
  const hidden = [{ folderKey: "0123456789abcdef0123456789abcdef", id: "a1" }];

  it("finds a note by its scope and id only", () => {
    expect(isHiddenSticky(hidden, "0123456789abcdef0123456789abcdef", "a1")).toBe(true);
    expect(isHiddenSticky(hidden, "general", "a1")).toBe(false);
    expect(isHiddenSticky(hidden, "0123456789abcdef0123456789abcdef", "b2")).toBe(false);
  });

  it("knows nothing while the scope or the id is unknown", () => {
    expect(isHiddenSticky(hidden, null, "a1")).toBe(false);
    expect(isHiddenSticky(hidden, "0123456789abcdef0123456789abcdef", null)).toBe(false);
    expect(isHiddenSticky([], "general", "a1")).toBe(false);
  });
});
