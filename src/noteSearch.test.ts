import { describe, expect, it } from "vitest";

import {
  findAll,
  firstFrom,
  fold,
  nearestFrom,
  queryFrom,
  stepped,
  type SearchFor,
} from "./noteSearch";

const plain = { matchCase: false, wholeWord: false };

/** Where each place starts. */
const starts = (text: string, search: SearchFor) => findAll(text, search).map(({ from }) => from);
/** What stands at each place. */
const found = (text: string, query: string) =>
  findAll(text, { query, ...plain }).map(({ from, to }) => text.slice(from, to));

describe("findAll", () => {
  it("finds every place, whatever its case", () => {
    expect(starts("Milk, milk and MILK", { query: "milk", ...plain })).toEqual([0, 6, 15]);
    expect(starts("Äpfel äpfel", { query: "äPFEL", ...plain })).toEqual([0, 6]);
  });

  it("keeps to the case on request", () => {
    expect(starts("Milk milk", { query: "milk", matchCase: true, wholeWord: false })).toEqual([5]);
  });

  it("finds nothing for nothing", () => {
    expect(starts("text", { query: "", ...plain })).toEqual([]);
    expect(starts("", { query: "a", ...plain })).toEqual([]);
  });

  it("takes signs of patterns as they stand", () => {
    expect(starts("a.c abc (x)* [ ]", { query: "a.c", ...plain })).toEqual([0]);
    expect(starts("a.c abc (x)* [ ]", { query: "(x)*", ...plain })).toEqual([8]);
  });

  it("never lets two places overlap", () => {
    expect(starts("aaaaa", { query: "aa", ...plain })).toEqual([0, 2]);
  });

  it("takes whole words only on request, in every script", () => {
    const whole = { matchCase: false, wholeWord: true };
    expect(starts("tag Tagebuch Vortag tag.", { query: "tag", ...whole })).toEqual([0, 20]);
    expect(starts("дом домой", { query: "дом", ...whole })).toEqual([0]);
    expect(starts("a_b a", { query: "a", ...whole })).toEqual([4]);
    // Signs have no word to be part of.
    expect(starts("a->b", { query: "->", ...whole })).toEqual([1]);
    // A letter outside the first plane is a letter too.
    expect(starts("𝒳tag tag", { query: "tag", ...whole })).toEqual([6]);
  });

  it("goes on inside a place that was no whole word", () => {
    expect(starts("aa aa a", { query: "a", matchCase: false, wholeWord: true })).toEqual([6]);
    expect(starts("xa a a", { query: "a a", matchCase: false, wholeWord: true })).toEqual([3]);
  });

  it("keeps the places right beside letters whose small form is longer", () => {
    expect(fold("\u0130stanbul")).toHaveLength("\u0130stanbul".length);
    expect(starts("\u0130\u0130 x", { query: "x", ...plain })).toEqual([3]);
    expect(starts("ΟΔΟΣ οδος", { query: "οδός".normalize("NFC"), ...plain })).toEqual([]);
    expect(starts("ΟΔΟΣ οδος", { query: "οδος", ...plain })).toEqual([0, 5]);
  });
});

describe("characters of several signs", () => {
  const ACUTE = "\u0301";
  const UMLAUT = "\u0308";
  const JOINER = "\u200d";

  it("never takes a letter from its accent", () => {
    expect(found(`e${ACUTE} e`, "e")).toEqual(["e"]);
    expect(starts(`e${ACUTE} e`, { query: "e", ...plain })).toEqual([3]);
    expect(found(`cafe${ACUTE}`, "cafe")).toEqual([]);
    expect(found(`cafe${ACUTE}`, "caf")).toEqual(["caf"]);
    // Two accents, of which the search names one.
    expect(found(`u${UMLAUT}\u0304`, "\u00fc")).toEqual([]);
  });

  it("finds a letter with its accent, whether in one piece or in two", () => {
    const two = `u${UMLAUT}`;
    expect(found(`\u00fcber ${two}ber \u00dcBER U${UMLAUT}BER`, "\u00fcber")).toEqual([
      "\u00fcber",
      `${two}ber`,
      "\u00dcBER",
      `U${UMLAUT}BER`,
    ]);
    expect(found(`T\u00fcr, T${two}r, Tor`, `t${two}r`)).toEqual(["T\u00fcr", `T${two}r`]);
    // What stands behind keeps its place.
    expect(findAll(`${two}${two} end`, { query: "end", ...plain })).toEqual([{ from: 5, to: 8 }]);
    expect(found("\ud55c", "\ud55c".normalize("NFD"))).toEqual(["\ud55c"]);
    expect(found("\ud55c".normalize("NFD"), "\ud558")).toEqual([]);
  });

  it("keeps emoji whole", () => {
    const [man, woman, girl] = ["\u{1f468}", "\u{1f469}", "\u{1f467}"];
    const family = [man, woman, girl].join(JOINER);
    expect(found(family, woman)).toEqual([]);
    expect(found(family, man)).toEqual([]);
    expect(found(`${family} ${woman}`, woman)).toEqual([woman]);
    expect(found(`a ${family}`, family)).toEqual([family]);
    const thumb = "\u{1f44d}";
    expect(found(`${thumb}\u{1f3fd} ${thumb}`, thumb)).toEqual([thumb]);
    expect(starts(`${thumb}\u{1f3fd} ${thumb}`, { query: thumb, ...plain })).toEqual([5]);
    // The variation sign makes the heart a red one: one character with it.
    expect(found("\u2764\ufe0f \u2764", "\u2764")).toEqual(["\u2764"]);
    expect(found("\u2764\ufe0f", "\u2764\ufe0f")).toEqual(["\u2764\ufe0f"]);
    // Half a sign is none.
    expect(found(thumb, thumb.slice(0, 1))).toEqual([]);
  });

  it("does not read a flag across two others", () => {
    const [d, e] = ["\u{1f1e9}", "\u{1f1ea}"];
    const flags = `${d}${e}${d}${e}`;
    expect(found(flags, `${e}${d}`)).toEqual([]);
    expect(starts(flags, { query: `${d}${e}`, ...plain })).toEqual([0, 4]);
  });

  it("stays quick in a long note of any script", () => {
    // Every line needs a closer look; the bound is generous, as the suite runs under load.
    for (const line of [
      "Ein Satz u\u0308ber Milch und Brot.\n",
      "\u{1f468}\u200d\u{1f469} \u0e19\u0e49\u0e33 a\n",
    ]) {
      const text = line.repeat(Math.ceil(1_000_000 / line.length));
      const start = performance.now();
      findAll(text, { query: "\u00fcber", ...plain });
      findAll(text, { query: "\u{1f469}", ...plain });
      findAll(text, { query: "e", ...plain });
      expect(performance.now() - start).toBeLessThan(6000);
    }
  });
});

describe("the steps", () => {
  it("finds the next place, from the top again after the last", () => {
    const places = [2, 8, 20].map((from) => ({ from, to: from + 1 }));
    expect([0, 2, 3, 20, 21].map((pos) => firstFrom(places, pos))).toEqual([0, 0, 1, 2, 3]);
    expect([0, 9, 21].map((pos) => nearestFrom(places, pos))).toEqual([0, 2, 0]);
    expect(nearestFrom([], 4)).toBe(-1);
  });

  it("goes around both ends", () => {
    expect(stepped(2, 3, 1)).toBe(0);
    expect(stepped(0, 3, -1)).toBe(2);
    expect(stepped(-1, 0, 1)).toBe(-1);
  });
});

describe("queryFrom", () => {
  it("takes a few words of one line", () => {
    expect(queryFrom("two words")).toBe("two words");
    expect(queryFrom("  ")).toBeNull();
    expect(queryFrom("one\ntwo")).toBeNull();
    expect(queryFrom("x".repeat(101))).toBeNull();
  });
});
