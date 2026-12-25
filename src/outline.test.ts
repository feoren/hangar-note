import { describe, expect, it, vi } from "vitest";

import {
  createOutlineStore,
  editorSections,
  entryAt,
  foldableTogether,
  headingAt,
  headingOf,
  headingsOf,
  NO_OUTLINE,
  outlineEntries,
  outlineHelps,
  sectionEnd,
} from "./outline";

const read = (text: string) => headingsOf(text.split("\n"));
const names = (text: string) =>
  read(text).map(({ level, text: name }) => `${String(level)} ${name}`);

describe("headingOf", () => {
  it("reads the level and the words without marks", () => {
    expect(headingOf("## Water **now**")).toEqual({ level: 2, text: "Water now" });
    expect(headingOf("   ###### Deep ##")).toEqual({ level: 6, text: "Deep" });
    expect(headingOf("# C#")).toEqual({ level: 1, text: "C#" });
    expect(headingOf("#")).toEqual({ level: 1, text: "" });
  });

  it("shows a link by its text", () => {
    const text = (line: string) => headingOf(line)?.text;
    expect(text('# See [the *plan*](https://example.com/a_(b) "x") now')).toBe("See the plan now");
    expect(text("# [Plan][ref] and [[Garden]]")).toBe("Plan and Garden");
    expect(text("# ![Logo](logo.png) [![Badge](b.png)](https://example.com)")).toBe("Logo Badge");
    expect(text("# <https://example.com>")).toBe("https://example.com");
    expect(text("# `a[0](x)` [ ] open")).toBe("a[0](x) [ ] open");
  });

  it("takes no tag, seven marks or indented code for a heading", () => {
    for (const line of ["#tag", "####### seven", "    # code", "text # not"]) {
      expect(headingOf(line)).toBeNull();
    }
  });
});

describe("headingsOf", () => {
  it("finds the headings with their places", () => {
    expect(read("# One\ntext\n## Two")).toEqual([
      { level: 1, from: 0, text: "One" },
      { level: 2, from: 11, text: "Two" },
    ]);
  });

  it("leaves out what stands in a code block", () => {
    expect(names("# A\n```sh\n# no\n```\n## B")).toEqual(["1 A", "2 B"]);
    expect(names("~~~\n# no\n```\n# no\n~~~\n# B")).toEqual(["1 B"]);
    expect(names("````\n```\n# no\n````\n# B")).toEqual(["1 B"]);
  });

  it("knows a block that is never closed, and code within a line", () => {
    expect(names("# A\n```\n# no")).toEqual(["1 A"]);
    expect(names("```x``` inline\n# A")).toEqual(["1 A"]);
  });

  it("knows a code block right behind the mark of a list or a quote", () => {
    for (const mark of ["- ", "* ", "+ ", "1. ", "1) ", "- 1. ", "> ", "> - ", "- > "]) {
      const inside = mark.replace(/[^> ]/g, " ");
      const text = [`# A`, `${mark}\`\`\`sh`, `${inside}# no`, `${inside}\`\`\``, "", "# B"];
      expect(names(text.join("\n")), mark).toEqual(["1 A", "1 B"]);
    }
  });

  it("ends a code block with its list, as the preview does", () => {
    expect(names("- list\n  ```\n  # no\n\n# B")).toEqual(["1 B"]);
  });

  it("takes a fence four blanks in for code, not for a fence", () => {
    expect(names("# A\n\n    ```\n\n# B")).toEqual(["1 A", "1 B"]);
  });

  it("leaves out the headings of a list or a quote", () => {
    expect(names("# A\n> # quoted\n\n- # listed\n\n  ## too\n\n# B")).toEqual(["1 A", "1 B"]);
  });
});

describe("sections", () => {
  const text = "intro\n# A\na\n## B\nb\n## C\nc\n# D\nd";
  const headings = read(text);

  it("finds the heading of a place", () => {
    expect(headingAt(headings, 0)).toBe(-1);
    expect(headingAt(headings, text.indexOf("# A"))).toBe(0);
    expect(headingAt(headings, text.indexOf("\nb") + 1)).toBe(1);
    expect(headingAt(headings, text.length)).toBe(3);
  });

  it("reaches to the next heading of its level or above", () => {
    const section = (index: number) =>
      text.slice(headings[index]?.from, sectionEnd(headings, index, text.length));
    expect(section(0)).toBe("# A\na\n## B\nb\n## C\nc");
    expect(section(1)).toBe("## B\nb");
    expect(section(3)).toBe("# D\nd");
  });

  it("folds all but a lone title together", () => {
    expect(foldableTogether(headings)).toEqual([0, 1, 2, 3]);
    expect(foldableTogether(read("# T\n## A\n## B"))).toEqual([1, 2]);
    expect(foldableTogether(read("# T"))).toEqual([0]);
    expect(foldableTogether([])).toEqual([]);
  });
});

describe("the outline", () => {
  const entries = outlineEntries(read("## A\n#\n#### B\n### C\n# D"), (from) => from);

  it("steps in by the headings above, not by their level, and leaves nameless ones out", () => {
    expect(entries.map(({ depth, text }) => `${String(depth)} ${text}`)).toEqual([
      "0 A",
      "1 B",
      "1 C",
      "0 D",
    ]);
  });

  it("helps from three headings in a note of thirty lines on", () => {
    expect(outlineHelps({ entries, lines: 30 })).toBe(true);
    expect(outlineHelps({ entries, lines: 29 })).toBe(false);
    expect(outlineHelps({ entries: entries.slice(0, 2), lines: 500 })).toBe(false);
  });

  it("finds the entry of a line", () => {
    const at = [3, 9, 20].map((line) => ({ line, depth: 0, text: "x" }));
    expect([0, 3, 8, 9, 99].map((line) => entryAt(at, line))).toEqual([-1, 0, 0, 1, 2]);
  });

  it("tells its readers of another outline only", () => {
    const store = createOutlineStore();
    const heard = vi.fn();
    const leave = store.subscribe(heard);
    store.set({ entries: [], lines: 5 });
    expect(store.get()).toBe(NO_OUTLINE);
    store.set({ entries, lines: 40 });
    store.set({ entries: [...entries], lines: 41 });
    expect(heard).toHaveBeenCalledTimes(1);
    leave();
    store.set(NO_OUTLINE);
    expect(heard).toHaveBeenCalledTimes(1);
  });

  it("reaches the editor that is there, and does nothing without one", () => {
    const store = createOutlineStore();
    const sections = editorSections(store);
    sections.jump(4);
    const own = { sectionLine: () => 0, revealHeading: vi.fn(), foldSections: vi.fn(() => true) };
    store.attach(own);
    sections.jump(4);
    sections.fold?.("foldAll");
    expect(own.revealHeading).toHaveBeenCalledExactlyOnceWith(4);
    expect(own.foldSections).toHaveBeenCalledExactlyOnceWith("foldAll");
  });
});
