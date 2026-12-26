import { describe, expect, it } from "vitest";

import { SHARED_SYMBOL_NAMES, SYMBOL_COLUMNS, SYMBOLS, symbolOf, symbolStep } from "./symbols";

describe("note symbols (ADR 0079)", () => {
  it("are the ones the backend takes, a theme a row", () => {
    expect(SYMBOLS).toEqual(SHARED_SYMBOL_NAMES);
    expect(new Set(SYMBOLS).size).toBe(SYMBOLS.length);
    expect(SYMBOLS.length % SYMBOL_COLUMNS).toBe(0);
  });

  it("shows nothing for a name of a newer version", () => {
    expect(symbolOf("star")).toBe("star");
    expect(symbolOf("rocket")).toBeNull();
    expect(symbolOf(undefined)).toBeNull();
  });

  it("moves through the grid and down to the last entry", () => {
    expect(symbolStep("ArrowRight", 0, 25)).toBe(1);
    expect(symbolStep("ArrowLeft", 0, 25)).toBe(0);
    expect(symbolStep("ArrowDown", 2, 25)).toBe(8);
    expect(symbolStep("ArrowDown", 20, 25)).toBe(24);
    expect(symbolStep("ArrowUp", 8, 25)).toBe(2);
    expect(symbolStep("ArrowUp", 2, 25)).toBe(2);
    expect(symbolStep("End", 2, 25)).toBe(24);
    expect(symbolStep("a", 2, 25)).toBeNull();
  });
});
