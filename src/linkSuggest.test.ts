import { describe, expect, it } from "vitest";

import { buildLinkIndex, linkHints } from "./linkSuggest";

const index = buildLinkIndex(
  [
    "Trip to Rome",
    "Rome",
    "Budget",
    "Twice",
    "twice",
    "abc",
    "todo",
    "Note 3",
    "2026-12-26",
    "東京タワー",
    "京都",
    "Ignored one",
  ],
  ["ignored ONE"],
  ["Note"],
);
const words = (line: string, own = "") => linkHints(line, index, own).map((hint) => hint.title);

describe("words that could be links", () => {
  it("are whole words naming one note, the longest title first", () => {
    expect(words("Our trip to rome and the BUDGET.")).toEqual(["trip to rome", "BUDGET"]);
    expect(words("Rome, budget")).toEqual(["Rome", "budget"]);
    expect(words("Romes budgetary prebudget budget_x")).toEqual([]);
  });

  it("leave out short, common, untitled, dated, doubled and refused titles", () => {
    expect(words("abc todo Note 3 2026-12-26 twice Ignored one")).toEqual([]);
  });

  it("never name the open note", () => {
    expect(words("Budget for Rome", "budget")).toEqual(["Rome"]);
  });

  it("stay out of links and addresses", () => {
    expect(words("[[Budget]] [Rome](x) https://x.org/Rome a@Budget.com www.Rome.it")).toEqual([]);
    expect(words("<b title=Rome> example.org/Budget")).toEqual([]);
    expect(linkHints("`Rome` Rome", index, "", [{ from: 0, to: 6 }])).toHaveLength(1);
  });

  it("finds Japanese and Chinese titles between other words, not inside one", () => {
    expect(words("明日は東京タワーに行く")).toEqual(["東京タワー"]);
    expect(words("京都へ行く")).toEqual(["京都"]);
    expect(words("東京都庁")).toEqual([]);
  });

  it("stays quick with 5000 titles and a long text", () => {
    const titles = Array.from({ length: 5000 }, (_, n) => `Project ${String(n)} overview`);
    const lines = Array.from(
      { length: 5000 },
      (_, n) => `Line ${String(n)}: see project ${String(n)} overview and the other projects.`,
    );
    const started = performance.now();
    const big = buildLinkIndex([...titles, "Budget"], [], ["Note"]);
    const built = performance.now();
    // The editor asks for the lines in sight only; 50 is a tall window.
    for (const line of lines.slice(0, 50)) linkHints(line, big, "");
    const shown = performance.now();
    expect(linkHints(lines[7] ?? "", big, "")).toHaveLength(1);
    console.info(
      `index ${(built - started).toFixed(1)} ms, 50 lines ${(shown - built).toFixed(1)} ms`,
    );
    expect(built - started).toBeLessThan(1000);
    expect(shown - built).toBeLessThan(500);
  });
});

describe("long lines without blanks", () => {
  const index = buildLinkIndex(["Rome"], [], []);
  // Built to meet every pattern that looks for a link or an address.
  const nasty = (length: number) =>
    ["@", "a@b", '"a@b",', "QmFzZTY0", "[[", "[a](", "<a", "![", "a.", "www.", "a://"].map((each) =>
      each.repeat(Math.ceil(length / each.length)).slice(0, length),
    );

  it("are read in no time", () => {
    const lines = [
      ...nasty(4_990),
      "@".repeat(4_000),
      "a@b".repeat(2_667),
      "QmFz".repeat(20_000),
      "[[".repeat(40_000),
      "罗马".repeat(10_000),
    ];
    const started = performance.now();
    for (const line of lines) linkHints(line, index, "");
    expect(performance.now() - started).toBeLessThan(1500);
  });

  it("above 5,000 characters are left alone", () => {
    expect(linkHints(`Rome ${"x".repeat(5_000)}`, index, "")).toEqual([]);
    expect(linkHints(`Rome ${"x".repeat(4_000)}`, index, "")).toHaveLength(1);
  });

  it("still leave links and addresses alone", () => {
    for (const line of [
      "[[Rome]]",
      "[Rome](x)",
      "![Rome](assets/a.png)",
      "<Rome>",
      "https://example.com/Rome",
      "www.example.com/Rome",
      "(www.Rome.de)",
      "rome@example.com",
      "Rome@example.com,",
      "example.com/Rome",
      "[see [a] [[Rome]]",
    ]) {
      expect(linkHints(line, index, ""), line).toEqual([]);
    }
    expect(linkHints("mail a@b.de about Rome.", index, "")).toHaveLength(1);
  });
});
