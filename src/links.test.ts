import { describe, expect, it } from "vitest";

import type { LinkTarget } from "./api";
import {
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
