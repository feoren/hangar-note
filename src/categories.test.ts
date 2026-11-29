import { describe, expect, it } from "vitest";

import {
  categoryCounts,
  categoryNameProblem,
  cleanCategoryName,
  filterByCategories,
  liveChoice,
  movedTo,
  rowCategories,
  rowDots,
  withMembership,
  type Category,
} from "./categories";

const work: Category = { id: "c1", name: "Work", color: "sky" };
const home: Category = { id: "c2", name: "Home", color: "mint" };
const ideas: Category = { id: "c3", name: "Ideas", color: "rose" };
const all = [work, home, ideas];

describe("names", () => {
  it("follows the backend's title rules with the color names' length", () => {
    expect(cleanCategoryName("  Work ")).toBe("Work");
    expect(cleanCategoryName("")).toBeNull();
    expect(cleanCategoryName("a\nb")).toBeNull();
    expect(cleanCategoryName("a b")).toBeNull();
    expect(cleanCategoryName("x".repeat(41))).toBeNull();
    expect(cleanCategoryName("😀".repeat(40))).toBe("😀".repeat(40));
  });

  it("says why a name cannot be used, without regard to case", () => {
    expect(categoryNameProblem("  ", all)).toBe("empty");
    expect(categoryNameProblem("a\tb", all)).toBe("invalid");
    expect(categoryNameProblem("wORK", all)).toBe("exists");
    expect(categoryNameProblem("WORK", all, "c1")).toBeNull();
    expect(categoryNameProblem("Travel", all)).toBeNull();
  });
});

describe("filter", () => {
  const rows = [
    { id: "a", categories: ["c1", "c3"] },
    { id: "b", categories: ["c2"] },
    { id: "c", categories: [] },
    { id: "d" },
  ];

  it("shows the rows in any chosen category, all without a choice", () => {
    expect(filterByCategories(rows, new Set()).map((r) => r.id)).toEqual(["a", "b", "c", "d"]);
    expect(filterByCategories(rows, new Set(["c3"])).map((r) => r.id)).toEqual(["a"]);
    expect(filterByCategories(rows, new Set(["c3", "c2"])).map((r) => r.id)).toEqual(["a", "b"]);
  });

  it("counts every membership", () => {
    expect(Array.from(categoryCounts(rows))).toEqual([
      ["c1", 1],
      ["c3", 1],
      ["c2", 1],
    ]);
  });

  it("drops a deleted category from the choice and keeps an unchanged one as it is", () => {
    const chosen = new Set(["c1", "gone"]);
    expect(Array.from(liveChoice(chosen, all))).toEqual(["c1"]);
    const kept = new Set(["c1"]);
    expect(liveChoice(kept, all)).toBe(kept);
  });
});

describe("rows", () => {
  it("shows known categories in their order, three dots and the rest as a number", () => {
    const row = { categories: ["c3", "gone", "c1"] };
    expect(rowCategories(row, all)).toEqual([work, ideas]);
    const many = Array.from({ length: 5 }, (_, n) => ({ ...work, id: `x${String(n)}` }));
    expect(rowDots(many).dots).toHaveLength(3);
    expect(rowDots(many).more).toBe(2);
    expect(rowDots([work]).more).toBe(0);
  });

  it("adds and removes a membership in the categories' order", () => {
    expect(withMembership(["c3"], "c1", true, all)).toEqual(["c1", "c3"]);
    expect(withMembership(["c1", "c3"], "c1", false, all)).toEqual(["c3"]);
    expect(withMembership(["c1"], "c1", true, all)).toEqual(["c1"]);
  });
});

describe("order", () => {
  it("moves left and right and stops at the ends", () => {
    expect(movedTo(all, "c2", -1)).toBe(0);
    expect(movedTo(all, "c2", 1)).toBe(2);
    expect(movedTo(all, "c1", -1)).toBeNull();
    expect(movedTo(all, "c3", 1)).toBeNull();
    expect(movedTo(all, "gone", 1)).toBeNull();
  });
});
