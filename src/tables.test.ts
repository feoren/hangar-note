import MarkdownIt from "markdown-it";
import { describe, expect, it } from "vitest";

import {
  cellSpan,
  columnAt,
  deleteColumn,
  deleteRow,
  displayWidth,
  emptyTable,
  formatTable,
  insertColumn,
  insertRow,
  parseTable,
  splitRow,
  type Table,
} from "./tables";

const read = (...lines: string[]): Table => {
  const table = parseTable(lines);
  if (table === null) throw new Error("no table");
  return table;
};

describe("reading a row", () => {
  it("splits with and without the outer bars", () => {
    expect(splitRow("| a | b |")).toEqual(["a", "b"]);
    expect(splitRow("a | b")).toEqual(["a", "b"]);
    expect(splitRow("|  |  |")).toEqual(["", ""]);
    expect(splitRow("| a | b")).toEqual(["a", "b"]);
  });

  it("keeps an escaped bar in its cell", () => {
    expect(splitRow("| a \\| b | c |")).toEqual(["a \\| b", "c"]);
    // Also behind two backslashes, as the preview reads it.
    expect(splitRow("| a \\\\| b |")).toEqual(["a \\\\| b"]);
  });

  it("knows which cell an offset stands in and where its content lies", () => {
    const line = "| ab | cd |  |";
    expect(columnAt(line, 0)).toBe(0);
    expect(columnAt(line, 3)).toBe(0);
    expect(columnAt(line, 6)).toBe(1);
    expect(columnAt(line, line.length)).toBe(2);
    expect(cellSpan(line, 1)).toEqual({ from: 7, to: 9 });
    expect(cellSpan(line, 2)).toEqual({ from: 12, to: 12 });
  });
});

describe("parsing a table", () => {
  it("reads the alignment of each column", () => {
    expect(read("|a|b|c|d|", "|---|:--|--:|:-:|").aligns).toEqual([
      "none",
      "left",
      "right",
      "center",
    ]);
  });

  it("refuses what is no table", () => {
    expect(parseTable(["a | b"])).toBeNull();
    expect(parseTable(["| a | b |", "| --- |"])).toBeNull();
    expect(parseTable(["| a |", "| text |"])).toBeNull();
    expect(parseTable(["a", "---"])).toBeNull();
  });
});

describe("width in a monospaced font", () => {
  it("counts wide characters twice and marks not at all", () => {
    expect(displayWidth("abc")).toBe(3);
    expect(displayWidth("日本")).toBe(4);
    expect(displayWidth("ｱ")).toBe(1);
    expect(displayWidth("Ａ")).toBe(2);
    expect(displayWidth("🙂")).toBe(2);
    expect(displayWidth("👨‍👩‍👧")).toBe(2);
    expect(displayWidth("❤️")).toBe(2);
    expect(displayWidth("é")).toBe(1);
    expect(displayWidth("é")).toBe(1);
  });
});

describe("aligning", () => {
  it("pads every column to its widest cell, three at least", () => {
    expect(formatTable(read("a|b", "-|-", "long cell|x"))).toEqual([
      "| a         | b   |",
      "| --------- | --- |",
      "| long cell | x   |",
    ]);
  });

  it("lines up wide characters and escaped bars", () => {
    expect(formatTable(read("| a | b |", "|--|--|", "| 日本語 | x\\|y |"))).toEqual([
      "| a      | b    |",
      "| ------ | ---- |",
      "| 日本語 | x\\|y |",
    ]);
  });

  it("keeps the alignment marks and the indent", () => {
    expect(formatTable(read("  |a|b|c|", "  |:--|:-:|--:|"))).toEqual([
      "  | a   | b   | c   |",
      "  | :-- | :-: | --: |",
    ]);
  });

  it("fills short rows and keeps cells beyond the last column", () => {
    expect(formatTable(read("|a|b|", "|-|-|", "|1|", "|1|2|extra|"))).toEqual([
      "| a   | b   |",
      "| --- | --- |",
      "| 1   |     |",
      "| 1   | 2   | extra |",
    ]);
  });

  it("does not stretch a column to a very long cell", () => {
    const long = "x".repeat(200);
    const lines = formatTable(read("|a|", "|-|", `|${long}|`));
    expect(lines[0]).toBe(`| a${" ".repeat(39)} |`);
    expect(lines[2]).toBe(`| ${long} |`);
  });

  it("is stable: formatting twice changes nothing", () => {
    const once = formatTable(read("|a|日本|", "|:-|-:|", "|1 \\| 2|🙂|"));
    expect(formatTable(read(...once))).toEqual(once);
  });
});

describe("rows and columns", () => {
  const table = read("|a|b|", "|-|:-:|", "|1|2|", "|3|4|");

  it("makes an empty table", () => {
    expect(formatTable(emptyTable(2, 1))).toEqual([
      "|     |     |",
      "| --- | --- |",
      "|     |     |",
    ]);
  });

  it("adds and removes rows, never the header", () => {
    expect(insertRow(table, 2).rows).toEqual([
      ["a", "b"],
      ["1", "2"],
      ["", ""],
      ["3", "4"],
    ]);
    expect(insertRow(table, 0).rows[1]).toEqual(["", ""]);
    expect(deleteRow(table, 1).rows).toEqual([
      ["a", "b"],
      ["3", "4"],
    ]);
    expect(deleteRow(table, 0)).toBe(table);
  });

  it("adds and removes columns, never the last one", () => {
    const wider = insertColumn(table, 1);
    expect(wider.aligns).toEqual(["none", "none", "center"]);
    expect(wider.rows[1]).toEqual(["1", "", "2"]);
    const narrower = deleteColumn(table, 0);
    expect(narrower.aligns).toEqual(["center"]);
    expect(narrower.rows[2]).toEqual(["4"]);
    expect(deleteColumn(narrower, 0)).toBe(narrower);
  });

  it("keeps the cells of a short row in their places when a column comes behind them", () => {
    expect(insertColumn(read("|a|b|", "|-|-|", "|1|"), 2).rows[1]).toEqual(["1", "", ""]);
  });
});

describe("cells as the preview reads them", () => {
  it("keeps non-breaking spaces and a zero width mark, trimming only blanks and tabs", () => {
    const row = "| \u00a0a\u00a0 |\t\ufeffb | \u00a0 |";
    expect(splitRow(row)).toEqual(["\u00a0a\u00a0", "\ufeffb", "\u00a0"]);
    expect(row.slice(cellSpan(row, 0).from, cellSpan(row, 0).to)).toBe("\u00a0a\u00a0");
    expect(splitRow("| a | \u00a0")).toEqual(["a", "\u00a0"]);
  });

  it.each(["| a|b | c |", "| a\\|b | c |", "| a\\\\|b | c |", "| a\\\\\\|b | c |"])(
    "cuts %j into as many cells as markdown-it",
    (row) => {
      const tokens = new MarkdownIt().parse(`| 1 | 2 | 3 |\n|-|-|-|\n${row}`, {});
      const texts = tokens.filter((token) => token.type === "inline").slice(3);
      const cells = splitRow(row);
      expect(texts.map((token) => token.content).filter((text) => text !== "")).toHaveLength(
        cells.length,
      );
    },
  );
});
