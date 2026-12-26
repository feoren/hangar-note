// Checklist, excerpt and capture cases taken from Hangar's src/noteText.test.ts.
import { describe, expect, it } from "vitest";

import {
  appendCapture,
  cardLines,
  checklistProgress,
  EXCERPT_LENGTH,
  editorText,
  fencedBody,
  isListLine,
  isTaskLine,
  EXCERPT_ITEM_SEPARATOR,
  noteExcerpt,
  noteLines,
  plainExcerpt,
  taskMarkOffset,
  toggleLinePrefix,
  toggleTaskAtLine,
  toggleWrap,
  tickedMarkOffsets,
  untickAll,
} from "./noteText";

describe("plainExcerpt (ADR 0017)", () => {
  it("reads a search hit's excerpt without Markdown and without the repeated title", () => {
    expect(
      plainExcerpt(
        "# Deploy steps 1. `pnpm build` on a clean checkout 2. Upload the bundle to staging 3. Smoke test the check…",
        "Deploy steps",
      ),
    ).toBe(
      "1. pnpm build on a clean checkout 2. Upload the bundle to staging 3. Smoke test the check…",
    );
    expect(
      plainExcerpt(
        "# Release checklist Version **2.4.0** of atlas-web, planned for Friday morning. ## Before the release - [x] Fre…",
        "Release checklist",
      ),
    ).toBe("Version 2.4.0 of atlas-web, planned for Friday morning. Before the release Fre…");
  });

  it("drops marks anywhere in the line and keeps words, links and ellipses", () => {
    expect(plainExcerpt("…the end ### Next - [ ] buy milk * [X] call 1. [ ] one", "Plan")).toBe(
      "…the end Next buy milk call one",
    );
    // A number stays: in one line a list number and a date read alike ("am 3. Dezember").
    expect(plainExcerpt("Termin am 3. Dezember 1) vorher", "x")).toBe(
      "Termin am 3. Dezember 1) vorher",
    );
    expect(plainExcerpt("see [[Deploy steps]] and ~~old~~ _new_ archived_at > quoted", "x")).toBe(
      "see Deploy steps and old new archived_at quoted",
    );
    // A title only drops as a whole word at the very start, never inside or after an ellipsis.
    expect(plainExcerpt("Planning ahead", "Plan")).toBe("Planning ahead");
    expect(plainExcerpt("…Plan b", "Plan")).toBe("…Plan b");
    expect(plainExcerpt("# Plan", "plan")).toBe("");
    expect(plainExcerpt("", "Plan")).toBe("");
  });
});

describe("checklists", () => {
  const text = "# Plan\n- [x] one\n- [ ] two\n  * [X] nested\n1. [ ] numbered\n- [] no\n";

  it("counts ticked and all tasks", () => {
    expect(checklistProgress(text)).toEqual({ done: 2, total: 4 });
    expect(checklistProgress("nothing")).toEqual({ done: 0, total: 0 });
  });

  it("ignores tasks inside code blocks", () => {
    expect(checklistProgress("```\n- [ ] code\n```\n- [ ] real\n~~~\n- [x] x\n~~~")).toEqual({
      done: 0,
      total: 1,
    });
  });

  it("toggles exactly the given line and keeps line endings", () => {
    expect(toggleTaskAtLine(text, 2)).toBe(text.replace("- [ ] two", "- [x] two"));
    expect(toggleTaskAtLine(text, 1)).toBe(text.replace("- [x] one", "- [ ] one"));
    expect(toggleTaskAtLine("a\r\n- [ ] b\r\n", 1)).toBe("a\r\n- [x] b\r\n");
    expect(toggleTaskAtLine(text, 0)).toBe(text);
    expect(toggleTaskAtLine(text, 99)).toBe(text);
    expect(toggleTaskAtLine("```\n- [ ] c\n```", 1)).toBe("```\n- [ ] c\n```");
  });

  it("finds task lines and the box position", () => {
    expect(isTaskLine(text, 3)).toBe(true);
    expect(isTaskLine(text, 5)).toBe(false);
    expect(taskMarkOffset("  - [ ] x")).toBe(5);
    expect(taskMarkOffset("- x")).toBeNull();
  });

  it("recognizes list items", () => {
    expect(isListLine("- a")).toBe(true);
    expect(isListLine("  12. a")).toBe(true);
    expect(isListLine("-a")).toBe(false);
    expect(isListLine("text")).toBe(false);
  });
});

describe("untickAll (ADR 0024)", () => {
  it("unticks every ticked task, at any depth, with any marker and either case", () => {
    const text = "# Pack\n- [x] tent\n  * [X] pegs\n\t+ [x] rope\n1. [x] map\n2) [ ] food\n";
    expect(untickAll(text)).toBe(
      "# Pack\n- [ ] tent\n  * [ ] pegs\n\t+ [ ] rope\n1. [ ] map\n2) [ ] food\n",
    );
    expect(checklistProgress(untickAll(text))).toEqual({ done: 0, total: 5 });
  });

  it("leaves code blocks, other boxes and the rest of each line alone", () => {
    const text = [
      "- [x] real [x] stays in the text",
      "```md",
      "- [x] code",
      "```",
      "~~~~",
      "- [X] tilde code",
      "```",
      "- [x] still code: a shorter or other fence does not close it",
      "~~~~",
      "[x] no list marker",
      "-[x] no space",
      "- [x]no space after",
      "- [x]",
    ].join("\n");
    expect(untickAll(text).split("\n")).toEqual([
      "- [ ] real [x] stays in the text",
      "```md",
      "- [x] code",
      "```",
      "~~~~",
      "- [X] tilde code",
      "```",
      "- [x] still code: a shorter or other fence does not close it",
      "~~~~",
      "[x] no list marker",
      "-[x] no space",
      "- [x]no space after",
      "- [ ]",
    ]);
  });

  it("keeps CRLF line endings and answers the text itself when nothing is ticked", () => {
    expect(untickAll("a\r\n- [x] b\r\n  - [X] c\r\n")).toBe("a\r\n- [ ] b\r\n  - [ ] c\r\n");
    const open = "- [ ] a\n- [ ] b";
    expect(untickAll(open)).toBe(open);
    expect(untickAll("")).toBe("");
  });

  it("names the offset of each ticked mark, for one change in the editor", () => {
    const text = "x\n- [x] a\n  - [ ] b\n  - [X] c";
    const offsets = tickedMarkOffsets(text);
    expect(offsets.map((at) => text[at])).toEqual(["x", "X"]);
    expect(offsets).toEqual([text.indexOf("[x]") + 1, text.indexOf("[X]") + 1]);
    const crlf = "a\r\n- [x] b";
    expect(tickedMarkOffsets(crlf).map((at) => crlf[at])).toEqual(["x"]);
  });
});

describe("fencedBody (ADR 0024)", () => {
  it("takes the lines between the fences", () => {
    expect(fencedBody("```ts\nconst a = 1;\n  return a;\n```")).toBe("const a = 1;\n  return a;");
    expect(fencedBody("~~~~\nx\n~~~~~")).toBe("x");
    expect(fencedBody("```\n```")).toBe("");
  });

  it("keeps a closing line that is no matching fence, and runs to the end without one", () => {
    expect(fencedBody("````\na\n```")).toBe("a\n```");
    expect(fencedBody("```\na\n~~~")).toBe("a\n~~~");
    expect(fencedBody("```\na\nb")).toBe("a\nb");
    expect(fencedBody("```\n``` not a fence")).toBe("``` not a fence");
  });

  it("drops the opening fence's indentation from the content, not more", () => {
    expect(fencedBody("  ```\n    deep\n  flat\n x\n  ```")).toBe("  deep\nflat\nx");
  });

  it("reads CRLF and answers text without a fence as it is", () => {
    expect(fencedBody("```\r\na\r\nb\r\n```")).toBe("a\nb");
    expect(fencedBody("plain")).toBe("plain");
  });
});

describe("links to other notes in the list and on cards (ADR 0016)", () => {
  it("show only their title", () => {
    expect(noteExcerpt("# Plan\nsee [[Ideas 2026]] and [[x]]", "Plan")).toBe(
      "see Ideas 2026 and x",
    );
    const lines = cardLines("# Plan\n- [ ] ask [[Anna]]\n- see [[Notes]]", "Plan");
    expect(lines.map((line) => line.text)).toEqual(["ask Anna", "see Notes"]);
    // Brackets that are no link stay.
    expect(noteExcerpt("a [b] c", "x")).toBe("a [b] c");
  });
});

describe("noteLines", () => {
  it("gives the first lines with text below the title, plain", () => {
    const text = "# Plan\n\n- [ ] write **tests**\n\n> quote\nthird";
    expect(noteLines(text, "Plan", 2)).toEqual(["write tests", "quote"]);
    expect(noteLines("Plan\none", "Plan", 2)).toEqual(["one"]);
    expect(noteLines("Plan", "Plan", 2)).toEqual([]);
    expect(noteLines("x\n" + "word ".repeat(80), "x", 2)[0]).toHaveLength(EXCERPT_LENGTH);
  });
});

describe("noteExcerpt", () => {
  it("skips the title line and Markdown characters", () => {
    expect(noteExcerpt("# Plan\n\n- [ ] write **tests**\n> quote", "Plan")).toBe(
      "write tests · quote",
    );
    expect(noteExcerpt("Plan", "Plan")).toBe("");
  });

  // An underscore inside a word is part of the word (CommonMark), only emphasis markers go.
  it("keeps underscores inside words and drops emphasis underscores", () => {
    expect(noteExcerpt("x\nAdd archived_at to __orders__ and _users_", "x")).toBe(
      "Add archived_at to orders and users",
    );
    expect(noteExcerpt("x\nsnake_case_name, 2_000 and MAX__LEN", "x")).toBe(
      "snake_case_name, 2_000 and MAX__LEN",
    );
    expect(noteExcerpt("x\n_ foo_ _ ___ über_straße имя_файла 名前_値 𝐀_𝐁", "x")).toBe(
      "foo über_straße имя_файла 名前_値 𝐀_𝐁",
    );
    // A letter written with a combining accent (NFD) still ends the word before the underscore.
    expect(noteExcerpt("x\nfiancé_list", "x")).toBe("fiancé_list");
  });

  // A checklist reads as separate entries, not as one sentence without punctuation.
  it("sets list items and checklist entries apart, prose runs on", () => {
    expect(noteExcerpt("Todo\n- [ ] milk\n- [x] bread\n* eggs\n1. butter", "Todo")).toBe(
      ["milk", "bread", "eggs", "butter"].join(EXCERPT_ITEM_SEPARATOR),
    );
    expect(noteExcerpt("Log\nfirst line\nsecond line", "Log")).toBe("first line second line");
    expect(noteExcerpt("Mix\nintro text\n- one\n- two\nafter", "Mix")).toBe(
      "intro text · one · two · after",
    );
  });

  it("shortens long text", () => {
    const excerpt = noteExcerpt("x\n" + "word ".repeat(80), "x");
    expect(Array.from(excerpt)).toHaveLength(120);
    expect(excerpt.endsWith("…")).toBe(true);
  });
});

describe("appendCapture", () => {
  it("adds time, source and the output as a code block", () => {
    expect(appendCapture("# Log\n\n", "error: x\r\n", "14:32", "Claude Code")).toBe(
      "# Log\n\n_14:32 · Claude Code_\n\n```\nerror: x\n```\n",
    );
    expect(appendCapture("", "a", "9:01", "")).toBe("_9:01_\n\n```\na\n```\n");
  });

  it("lets the caller word the heading, with the source still escaped", () => {
    const from = (time: string, label: string) => `Aus ${label}, ${time}`;
    expect(appendCapture("", "a", "26. Nov.", "my_shop", from)).toBe(
      "_Aus my\\_shop, 26. Nov._\n\n```\na\n```\n",
    );
  });

  it("uses a longer fence when the output contains one", () => {
    expect(appendCapture("", "```js\nx\n```", "1", "")).toContain("````\n```js");
  });

  it("keeps the session title on one plain line in the heading", () => {
    // The program sets the title (OSC 0/2); it must not break out of the italic heading.
    expect(appendCapture("", "a", "9:01", "x_y *b* `c` [d](e)\n# Head\u0007")).toBe(
      "_9:01 · x\\_y \\*b\\* \\`c\\` \\[d\\](e) # Head_\n\n```\na\n```\n",
    );
    expect(appendCapture("", "a", "9:01", "\r\n\u001b\t")).toBe("_9:01_\n\n```\na\n```\n");
    // A tilde is escaped too: "~~x~~" never strikes through, and the title keeps it as typed.
    expect(appendCapture("", "a", "9:01", "~~x~~ PROGRA~1")).toBe(
      "_9:01 · \\~\\~x\\~\\~ PROGRA\\~1_\n\n```\na\n```\n",
    );
  });
});

describe("formatting toggles", () => {
  it("wraps the selection and unwraps it again", () => {
    const text = "ein Wort hier";
    const bold = toggleWrap(text, 4, 8, "**");
    expect(bold).toEqual({
      from: 4,
      to: 8,
      insert: "**Wort**",
      selection: { anchor: 6, head: 10 },
    });
    const applied = "ein **Wort** hier";
    expect(toggleWrap(applied, 6, 10, "**")).toEqual({
      from: 4,
      to: 12,
      insert: "Wort",
      selection: { anchor: 4, head: 8 },
    });
    // The whole marked word selected.
    expect(toggleWrap(applied, 4, 12, "**").insert).toBe("Wort");
    // Without a selection the cursor lands between the marks.
    expect(toggleWrap("", 0, 0, "~~")).toEqual({
      from: 0,
      to: 0,
      insert: "~~~~",
      selection: { anchor: 2, head: 2 },
    });
  });

  it("turns lines into bullets or tasks and back", () => {
    expect(toggleLinePrefix(["Milch", "  Brot"], "bullet")).toEqual(["- Milch", "  - Brot"]);
    expect(toggleLinePrefix(["- Milch", "- Brot"], "bullet")).toEqual(["Milch", "Brot"]);
    expect(toggleLinePrefix(["- Milch"], "task")).toEqual(["- [ ] Milch"]);
    expect(toggleLinePrefix(["- [x] Milch", "- [ ] Brot"], "task")).toEqual(["Milch", "Brot"]);
    expect(toggleLinePrefix(["- [ ] Milch"], "bullet")).toEqual(["- Milch"]);
    expect(toggleLinePrefix(["Milch", "- Brot"], "bullet")).toEqual(["- Milch", "- Brot"]);
    // Blank lines between others stay blank; a blank line alone starts a list.
    expect(toggleLinePrefix(["Milch", "", "Brot"], "bullet")).toEqual(["- Milch", "", "- Brot"]);
    expect(toggleLinePrefix(["- Milch", "", "- Brot"], "bullet")).toEqual(["Milch", "", "Brot"]);
    expect(toggleLinePrefix([""], "task")).toEqual(["- [ ] "]);
    // What is one already stays as it is, its tick included.
    expect(toggleLinePrefix(["- [x] Milch", "Brot"], "task")).toEqual([
      "- [x] Milch",
      "- [ ] Brot",
    ]);
  });

  it("puts the mark inside a quote", () => {
    expect(toggleLinePrefix(["> Milch"], "heading")).toEqual(["> ## Milch"]);
    expect(toggleLinePrefix(["> ## Milch"], "heading")).toEqual(["> Milch"]);
    expect(toggleLinePrefix(["> > Milch"], "bullet")).toEqual(["> > - Milch"]);
    expect(toggleLinePrefix(["> - Milch"], "task")).toEqual(["> - [ ] Milch"]);
    expect(toggleLinePrefix(["> - [ ] Milch"], "task")).toEqual(["> Milch"]);
    expect(toggleLinePrefix(["> Milch", ">", "> Brot"], "bullet")).toEqual([
      "> - Milch",
      ">",
      "> - Brot",
    ]);
  });

  it("finds the box of a task line", () => {
    expect(taskMarkOffset("- [ ] a")).toBe(3);
    expect(taskMarkOffset("  * [x] a")).toBe(5);
    expect(taskMarkOffset("1. [ ] a")).toBe(4);
    expect(taskMarkOffset("- a")).toBeNull();
  });
});

describe("editorText", () => {
  it("keeps only LF line ends, as the editor does, so the cursor fits the document", () => {
    const raw = "# Plan\r\n- [ ] eins\r\n- [x] zwei\rdrei\n";
    const text = editorText(raw);
    expect(text).toBe("# Plan\n- [ ] eins\n- [x] zwei\ndrei\n");
    expect(text.split("\n")).toHaveLength(raw.split(/\r\n?|\n/).length);
    expect(editorText("schon LF\n")).toBe("schon LF\n");
  });
});

describe("cardLines", () => {
  it("draws tasks with their line, lists, headings and prose, without the title line", () => {
    const text =
      "# Einkaufen\n\n- [x] **Milch**\n- [ ] Brot\n## Später\n1. Eins\n* Zwei\nText _hier_";
    expect(cardLines(text, "Einkaufen")).toEqual([
      { kind: "task", text: "Milch", done: true, line: 2, source: "- [x] **Milch**" },
      { kind: "task", text: "Brot", done: false, line: 3, source: "- [ ] Brot" },
      { kind: "heading", text: "Später" },
      { kind: "bullet", text: "Eins", marker: "1." },
      { kind: "bullet", text: "Zwei", marker: "•" },
      { kind: "text", text: "Text hier" },
    ]);
  });

  it("keeps a first line that is not the title, skips code and stops at the limit", () => {
    const text = "Erste Zeile\n```\n- [ ] kein Punkt\n```\n- [ ] echt\n" + "x\n".repeat(20);
    const lines = cardLines(text, "Anders", 3);
    expect(lines).toHaveLength(3);
    expect(lines[0]).toEqual({ kind: "text", text: "Erste Zeile" });
    expect(lines[1]).toMatchObject({ kind: "task", text: "echt", line: 4 });
  });
});

describe("images in the list and on cards (ADR 0038)", () => {
  const link = `![Coast](assets/${"a".repeat(64)}.png)`;

  it("read as their alternative text, never as an address", () => {
    expect(noteExcerpt(`# Trip\n\n${link} by train`, "Trip")).toBe("Coast by train");
    expect(plainExcerpt(`…see ${link} now…`, "Trip")).toBe("…see Coast now…");
    expect(JSON.stringify(cardLines(`# Trip\n\n${link}\nText`, "Trip"))).not.toContain("assets");
  });
});

describe("a table in an excerpt (ADR 0060)", () => {
  const text = "# Plan\n\n| Item | Who |\n|---|:-:|\n| Tent | Sam |\n|  | Kim |\n| a \\| b |  |\n";

  it("reads as its cells, without the delimiter row", () => {
    expect(noteExcerpt(text, "Plan")).toBe("Item · Who · Tent · Sam · Kim · a | b");
    expect(noteLines(text, "Plan", 2)).toEqual(["Item · Who", "Tent · Sam"]);
    expect(cardLines(text, "Plan", 2)).toEqual([
      { kind: "text", text: "Item · Who" },
      { kind: "text", text: "Tent · Sam" },
    ]);
  });

  it("leaves bars in code and prose alone", () => {
    expect(noteExcerpt("```\n| a |\n|---|\n```\ndu . | sort", "x")).toBe("| a | du . | sort");
    expect(plainExcerpt("du -ah . | sort -rh | head", "x")).toBe("du -ah . | sort -rh | head");
  });

  it("reads as cells in a search hit, which is one line", () => {
    expect(plainExcerpt("Plan | Item | Who | |---|---| | Tent | Sam |", "Plan")).toBe(
      "Item · Who · Tent · Sam",
    );
    expect(plainExcerpt("…| Tent | Sam | | Stove | Kim |…", "x")).toBe(
      "… · Tent · Sam · Stove · Kim · …",
    );
  });
});
