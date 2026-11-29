import { describe, expect, it } from "vitest";

import {
  diffCounts,
  foldUnchanged,
  formatBytes,
  kindLabel,
  lineDiff,
  MAX_DIFF_CELLS,
  shownVersions,
  type DiffLine,
  type VersionRow,
} from "./versions";

const row = (id: string, at: number, same = false): VersionRow => ({
  id,
  at,
  kind: "edit",
  bytes: 1,
  preview: id,
  same,
});

describe("shownVersions", () => {
  it("leaves out a version that holds the text as it is now, newest first", () => {
    const rows = [row("a", 1), row("b", 3, true), row("c", 2)];
    expect(shownVersions(rows).map((each) => each.id)).toEqual(["c", "a"]);
  });
});

describe("kindLabel", () => {
  it("marks every kind but the usual one", () => {
    expect(kindLabel("edit")).toBeNull();
    expect(kindLabel("cut")).toBe("versions.kindCut");
    expect(kindLabel("restore")).toBe("versions.kindRestore");
    expect(kindLabel("outside")).toBe("versions.kindOutside");
  });
});

describe("lineDiff", () => {
  const kinds = (diff: DiffLine[] | null) => diff?.map((line) => `${line.kind}:${line.text}`);

  it("shows what comes back and what goes, in the version's order", () => {
    const now = "# Plan\nmilk\nbread\nend";
    const version = "# Plan\nmilk\neggs\ncheese\nend";
    expect(kinds(lineDiff(now, version))).toEqual([
      "same:# Plan",
      "same:milk",
      "gone:bread",
      "back:eggs",
      "back:cheese",
      "same:end",
    ]);
    expect(diffCounts(lineDiff(now, version) ?? [])).toEqual({ back: 2, gone: 1 });
  });

  it("treats CRLF like LF and an empty text as no lines", () => {
    expect(kinds(lineDiff("a\r\nb", "a\nb"))).toEqual(["same:a", "same:b"]);
    expect(kinds(lineDiff("", "a"))).toEqual(["back:a"]);
    expect(kinds(lineDiff("a", ""))).toEqual(["gone:a"]);
    expect(lineDiff("", "")).toEqual([]);
  });

  it("brings back text deleted from the middle of a long note", () => {
    const body = Array.from({ length: 400 }, (_, n) => `line ${String(n)}`);
    const now = [...body.slice(0, 100), ...body.slice(300)].join("\n");
    const diff = lineDiff(now, body.join("\n")) ?? [];
    expect(diffCounts(diff)).toEqual({ back: 200, gone: 0 });
    expect(diff).toHaveLength(400);
  });

  it("refuses a middle part too large to compare instead of holding up the window", () => {
    const side = Math.ceil(Math.sqrt(MAX_DIFF_CELLS)) + 1;
    const a = Array.from({ length: side }, (_, n) => `a${String(n)}`).join("\n");
    const b = Array.from({ length: side }, (_, n) => `b${String(n)}`).join("\n");
    expect(lineDiff(a, b)).toBeNull();
    // The same lines at both ends do not count toward the bound.
    const shared = Array.from({ length: side }, (_, n) => `s${String(n)}`).join("\n");
    expect(lineDiff(`${shared}\nx`, `${shared}\ny`)).not.toBeNull();
  });
});

describe("foldUnchanged", () => {
  const same = (n: number): DiffLine[] =>
    Array.from({ length: n }, (_, i) => ({ kind: "same", text: String(i) }));

  it("keeps context around a change and folds the rest", () => {
    const diff: DiffLine[] = [...same(10), { kind: "back", text: "x" }, ...same(10)];
    const folded = foldUnchanged(diff, 2);
    expect(folded[0]).toEqual({ kind: "fold", count: 8 });
    expect(folded.slice(1, 4).map((item) => item.kind)).toEqual(["same", "same", "back"]);
    expect(folded.at(-1)).toEqual({ kind: "fold", count: 8 });
  });

  it("never folds a run that would hide fewer than two lines, nor a text without a change", () => {
    const diff: DiffLine[] = [...same(3), { kind: "gone", text: "x" }];
    expect(foldUnchanged(diff, 2)).toEqual(diff);
    expect(foldUnchanged(same(30), 2)).toEqual(same(30));
  });
});

describe("formatBytes", () => {
  it("names bytes, kilobytes and megabytes in the language", () => {
    expect(formatBytes(12, "en")).toBe("12 byte");
    expect(formatBytes(340_000, "en")).toBe("340 kB");
    expect(formatBytes(1_250_000, "en")).toBe("1.3 MB");
    expect(formatBytes(1_250_000, "de")).toBe("1,3 MB");
  });
});
