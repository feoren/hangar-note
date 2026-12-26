import { describe, expect, it } from "vitest";

import type { LinkTarget } from "./api";
import { forEachLine, noteExcerpt } from "./noteText";
import { splitParts } from "./splitText";
import {
  backlinkPlaces,
  linkable,
  linkAt,
  lineLinks,
  LINK_DRAG_PX,
  linkSuggestions,
  MAX_TARGET_CHARS,
  plainClickOpens,
  restoreAfterFollow,
  type LinkClick,
  normalizeTitle,
  resolveLink,
  textLinks,
  typedLink,
} from "./links";

function target(folderKey: string, id: string, title: string, updatedAt: number): LinkTarget {
  return {
    folderKey,
    path: folderKey === "general" ? null : `C:\\${folderKey}`,
    id,
    title,
    updatedAt,
  };
}

describe("finding links (ADR 0016, the same rules as links.rs)", () => {
  it("finds links with the range of their target", () => {
    const line = "See [[Ideas]] and [[Plan B]].";
    const found = lineLinks(line);
    expect(found.map((link) => link.target)).toEqual(["Ideas", "Plan B"]);
    expect(line.slice(found[0]?.from, found[0]?.to)).toBe("Ideas");
  });

  it("skips code spans and fenced code", () => {
    expect(lineLinks("`[[a]]` and ``x [[b]] y`` but [[c]]").map((l) => l.target)).toEqual(["c"]);
    expect(lineLinks("a ` [[b]]").map((l) => l.target)).toEqual(["b"]);
    const text = "[[one]]\n```\n[[code]]\n```\n[[two]]";
    expect(textLinks(text).map((l) => l.target)).toEqual(["one", "two"]);
    expect(textLinks("~~~~\n[[x]]\n~~~\n[[y]]\n~~~~\n[[z]]").map((l) => l.target)).toEqual(["z"]);
  });

  it("is no link when empty, broken, too long or holding a bracket or a control", () => {
    for (const line of ["[[]]", "[[  ]]", "[[open", "[[a]b]]", "[single]", "[[tab\there]]"]) {
      expect(lineLinks(line), line).toEqual([]);
    }
    expect(lineLinks("[[[x]]").map((l) => l.target)).toEqual(["x"]);
    expect(lineLinks(`[[${"a".repeat(MAX_TARGET_CHARS + 1)}]]`)).toEqual([]);
    expect(lineLinks(`[[${"a".repeat(MAX_TARGET_CHARS)}]]`)).toHaveLength(1);
  });

  it("keeps offsets right after a CRLF line", () => {
    const text = "a\r\n[[Ideas]]\r\n";
    const [link] = textLinks(text);
    expect(text.slice(link?.from, link?.to)).toBe("Ideas");
  });

  it("knows the link at a column, its brackets included", () => {
    const line = "x [[Plan]] y";
    expect(linkAt(line, 2)?.target).toBe("Plan");
    expect(linkAt(line, 6)?.target).toBe("Plan");
    expect(linkAt(line, 10)?.target).toBe("Plan");
    expect(linkAt(line, 0)).toBeNull();
    expect(linkAt(line, 12)).toBeNull();
  });

  it("says which titles can stand in a link", () => {
    expect(linkable("Plan B")).toBe(true);
    expect(linkable("Äpfel & Birnen")).toBe(true);
    expect(linkable("a [b]")).toBe(false);
    expect(linkable(" ")).toBe(false);
    expect(linkable("a\u2028b")).toBe(false);
    expect(normalizeTitle("  IDEAS ")).toBe("ideas");
  });
});

/**
 * The rules of `lineLinks` written down plainly, without regard to speed: every inline code span
 * found by scanning for the closing run, and for each `[[` the first `]]` after it. The real one
 * must find exactly the same links.
 */
function plainLineLinks(line: string): { from: number; to: number; target: string }[] {
  const spans: [number, number][] = [];
  let at = 0;
  while (at < line.length) {
    if (line[at] !== "`") {
      at += 1;
      continue;
    }
    let run = 0;
    while (line[at + run] === "`") run += 1;
    let look = at + run;
    let closed: number | null = null;
    while (look < line.length) {
      let other = 0;
      while (line[look + other] === "`") other += 1;
      if (other === run) {
        closed = look + other;
        break;
      }
      look += Math.max(other, 1);
    }
    if (closed === null) at += run;
    else {
      spans.push([at, closed]);
      at = closed;
    }
  }
  const links: { from: number; to: number; target: string }[] = [];
  let from = 0;
  for (;;) {
    const open = line.indexOf("[[", from);
    if (open < 0) break;
    const close = line.indexOf("]]", open + 2);
    if (close < 0) break;
    const target = line.slice(open + 2, close);
    if (target.includes("[") || spans.some(([a, b]) => open >= a && open < b)) {
      from = open + 1;
      continue;
    }
    if (linkable(target)) links.push({ from: open + 2, to: close, target });
    from = close + 2;
  }
  return links;
}

/** A small seeded generator (mulberry32), so every run tests the same lines. */
function seeded(seed: number): () => number {
  let state = seed;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
}

describe("finding links in long lines", () => {
  const MIB = 1024 * 1024;

  it("finds the same links as the plain rules in many mixed lines", () => {
    const random = seeded(24);
    const pieces = ["`", "``", "[", "[[", "]", "]]", "a", "b ", "\t", "[[x]]", "`a`"];
    for (let round = 0; round < 3000; round += 1) {
      const length = 1 + Math.floor(random() * 30);
      let line = "";
      for (let i = 0; i < length; i += 1) {
        line += pieces[Math.floor(random() * pieces.length)] ?? "";
      }
      expect(lineLinks(line), JSON.stringify(line)).toEqual(plainLineLinks(line));
    }
  });

  // Each line once took time growing with the square of its length: every link was checked
  // against every code span of the line, and every "[[" searched to the end again. A 1 MiB line
  // now takes milliseconds; the bound leaves room for a slow machine but not for the square.
  it("reads a 1 MiB line of code spans and links in linear time", () => {
    const numbered = Array.from({ length: MIB / 8 }, (_, i) => `[[t${String(i)}]]`).join("");
    // Code spans that never close, each of another length: each one used to search to the end.
    const unclosed = Array.from({ length: 1000 }, (_, i) => `${"`".repeat(i + 1)}a`).join("");
    const cases: [string, string, number][] = [
      ["code spans and links", "`a`[[x]]".repeat(MIB / 8), MIB / 8],
      ["numbered links", numbered, MIB / 8],
      ["openings without an end", `${"[[a".repeat(MIB / 3)}]]`, 1],
      ["unclosed code spans", `[[x]]${unclosed}${"a".repeat(MIB / 2)}[[y]]`, 2],
    ];
    for (const [name, line, links] of cases) {
      const started = performance.now();
      const found = lineLinks(line);
      const took = performance.now() - started;
      expect(
        took,
        `${name}: ${String(line.length)} units, ${String(Math.round(took))} ms`,
      ).toBeLessThan(1500);
      expect(found, name).toHaveLength(links);
    }
    expect(lineLinks("`a`[[x]]".repeat(4)).map((link) => link.target)).toEqual([
      "x",
      "x",
      "x",
      "x",
    ]);
  }, 120_000);
});

describe("where a note linking here lies (ADR 0024)", () => {
  const placeOf = (path: string | null) => (path === null ? "Private" : path.slice(3));
  const here = target("general", "a", "Plan", 1);
  const atlas = target("atlas", "b", "Plan", 2);
  const shop = target("shop", "c", "Ideas", 3);

  it("names the project or level only for a note from elsewhere", () => {
    const rows = backlinkPlaces([here, atlas, shop], { key: "general", path: null }, placeOf);
    expect(rows.map((row) => [row.note.id, row.place])).toEqual([
      ["a", null],
      ["b", "atlas"],
      ["c", "shop"],
    ]);
  });

  it("names General when the open note lies in a project", () => {
    const rows = backlinkPlaces([here, atlas], { key: "atlas", path: atlas.path }, placeOf);
    expect(rows.map((row) => row.place)).toEqual(["Private", null]);
  });

  it("compares the folders while the open note's key is not known yet", () => {
    const rows = backlinkPlaces([here, atlas], { key: null, path: atlas.path }, placeOf);
    expect(rows.map((row) => row.place)).toEqual(["Private", null]);
  });
});

describe("resolving a link", () => {
  const all = [
    target("general", "1", "Ideas", 50),
    target("aaaa", "2", "ideas", 90),
    target("aaaa", "3", "Ideas", 10),
  ];

  it("takes the own scope first, then the newest of all", () => {
    expect(resolveLink(all, "aaaa", "Ideas")?.id).toBe("2");
    expect(resolveLink(all, "general", " IDEAS ")?.id).toBe("1");
    expect(resolveLink(all, "bbbb", "ideas")?.id).toBe("2");
    expect(resolveLink(all, "general", "missing")).toBeNull();
    expect(resolveLink(all, "general", " ")).toBeNull();
  });

  it("picks the same note for equal times whatever the order", () => {
    const same = [
      target("bbbb", "9", "Same", 5),
      target("aaaa", "8", "Same", 5),
      target("aaaa", "7", "Same", 5),
    ];
    expect(resolveLink(same, "cccc", "same")?.id).toBe("7");
    expect(resolveLink([...same].reverse(), "cccc", "same")?.id).toBe("7");
  });
});

describe("completing a link while typing", () => {
  const all = [
    target("general", "1", "Plan", 10),
    target("aaaa", "2", "Project plan", 30),
    target("aaaa", "3", "Planets", 5),
    target("general", "4", "plan", 99),
    target("general", "5", "No [link]", 99),
  ];

  it("offers titles that start with the typed text first, the own scope first", () => {
    expect(linkSuggestions(all, "pla", "aaaa")).toEqual(["Planets", "plan", "Project plan"]);
    expect(linkSuggestions(all, "pla", "general")).toEqual(["plan", "Planets", "Project plan"]);
  });

  it("offers each title once, only linkable ones, at most the limit", () => {
    expect(linkSuggestions(all, "", "general", 10)).not.toContain("No [link]");
    expect(linkSuggestions(all, "", "general", 2)).toHaveLength(2);
    expect(
      linkSuggestions(all, "plan", "general").filter((t) => normalizeTitle(t) === "plan"),
    ).toHaveLength(1);
    expect(linkSuggestions(all, "xyz", "general")).toEqual([]);
  });

  it("knows the typed start of a link before the cursor", () => {
    expect(typedLink("See [[Pla")).toBe("Pla");
    expect(typedLink("See [[")).toBe("");
    expect(typedLink("See [[Plan]] and")).toBeNull();
    expect(typedLink("See [Pla")).toBeNull();
    expect(typedLink(`[[${"a".repeat(MAX_TARGET_CHARS + 1)}`)).toBeNull();
  });
});

describe("one click opens a link (ADR 0016)", () => {
  const click: LinkClick = {
    button: 0,
    shift: false,
    alt: false,
    ctrl: false,
    meta: false,
    clicks: 1,
    moved: 0,
    selectionEmpty: true,
    onTitle: true,
    cursorInLink: false,
  };

  it("opens on a plain click on the title while the cursor is elsewhere", () => {
    expect(plainClickOpens(click)).toBe(true);
    expect(plainClickOpens({ ...click, moved: LINK_DRAG_PX })).toBe(true);
  });

  it("lets the person edit the link: the cursor in it, or a click on a bracket", () => {
    expect(plainClickOpens({ ...click, cursorInLink: true })).toBe(false);
    expect(plainClickOpens({ ...click, onTitle: false })).toBe(false);
  });

  it("never opens on a selection: a drag, Shift, a double click", () => {
    expect(plainClickOpens({ ...click, moved: LINK_DRAG_PX + 1 })).toBe(false);
    expect(plainClickOpens({ ...click, selectionEmpty: false })).toBe(false);
    expect(plainClickOpens({ ...click, shift: true })).toBe(false);
    expect(plainClickOpens({ ...click, clicks: 2 })).toBe(false);
  });

  it("leaves other buttons and modifiers to their own ways", () => {
    expect(plainClickOpens({ ...click, button: 2 })).toBe(false);
    expect(plainClickOpens({ ...click, alt: true })).toBe(false);
    expect(plainClickOpens({ ...click, ctrl: true })).toBe(false);
    expect(plainClickOpens({ ...click, meta: true })).toBe(false);
  });
});

describe("the cursor after a click that follows a link (ADR 0016)", () => {
  const same = (a: number, b: number) => a === b;

  it("goes back where it was, so the next click on the link follows it again", () => {
    expect(restoreAfterFollow(3, 17, 17, same)).toBe(3);
  });

  it("stays where the person moved it meanwhile", () => {
    expect(restoreAfterFollow(3, 17, 18, same)).toBeNull();
  });
});

describe("three backticks around words in a line", () => {
  it("open no code block for links, tasks, splitting and repeating", () => {
    const inline = "```npm i```";
    expect(textLinks(`${inline}\n[[Trip]]`).map((link) => link.target)).toEqual(["Trip"]);
    const lines: string[] = [];
    forEachLine(`${inline}\nnext`, (line) => lines.push(line));
    expect(lines).toEqual([inline, "next"]);
    const text = `${inline}\n## Trip\npack`;
    expect(splitParts(text, text.length, text.length)?.title).toBe("Trip");
    expect(noteExcerpt(`${inline}\nnext`, "x")).toContain("npm i");
  });
});
