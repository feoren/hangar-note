import { describe, expect, it } from "vitest";

import { suggestedSearchName } from "./savedSearch";

describe("suggestedSearchName", () => {
  it("is the search text on one line", () => {
    expect(suggestedSearchName("  has:tasks   work ")).toBe("has:tasks work");
  });

  it("is cut to the limit of a name without halving a character", () => {
    const name = suggestedSearchName(`${"a".repeat(39)}\u{1F600}bc`);
    expect(Array.from(name)).toHaveLength(40);
    expect(name.endsWith("\u{1F600}")).toBe(true);
  });
});
