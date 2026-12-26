import { describe, expect, it } from "vitest";

import {
  folded,
  isBlank,
  MAX_RECENT,
  movedChoice,
  sectionsFor,
  withRecent,
  type CommandGroup,
  type CommandText,
} from "./commandSearch";

const command = (
  group: CommandGroup,
  id: string,
  label: string,
  ...keywords: string[]
): CommandText => ({ id, group, label, keywords });

const COMMANDS: CommandText[] = [
  command("note", "print", "Drucken …", "papier", "pdf"),
  command("note", "desktop", "Auf den Desktop", "haftnotiz"),
  command("note", "heading", "Überschrift", "formatieren"),
  command("note", "sky", "Farbe: Arbeit", "Himmel", "hellblau", "blau"),
  command("general", "new", "Neue Notiz", "erstellen"),
  command("general", "arrange", "Haftnotizen ordnen", "desktop"),
  command("general", "blue", "Gehe zu: Blaupause"),
];
const CONTEXTS = { note: "Diese Notiz", general: "Allgemein" };

function found(query: string, recent: string[] = []): string[] {
  return sectionsFor(COMMANDS, query, recent, CONTEXTS).map(
    ({ kind, items }) => `${kind}: ${items.map((item) => item.id).join(" ")}`,
  );
}

describe("finding commands (ADR 0059)", () => {
  it("compares without upper case and accents", () => {
    expect(folded("ÜBERSCHRIFT Größe Ąłė ΣΑΣ")).toBe("uberschrift grosse ale σασ");
    expect(found("uber")).toEqual(["note: heading"]);
    expect(found("ÜBERSCHRIFT")).toEqual(["note: heading"]);
  });

  it("finds the words the assignment names", () => {
    expect(found("drucken")).toEqual(["note: print"]);
    expect(found("auf den Desktop")).toEqual(["note: desktop"]);
    // A name before a keyword, whatever group it is in.
    expect(found("blau")).toEqual(["general: blue", "note: sky"]);
  });

  it("puts the start of a name first, then its words, then the keywords, then inside a word", () => {
    const list = [
      command("general", "inside", "Umdrucken"),
      command("general", "keyword", "Papier", "drucken"),
      command("general", "word", "Alles drucken"),
      command("general", "start", "Drucken"),
    ];
    const [section] = sectionsFor(list, "druck", [], CONTEXTS);
    expect(section?.items.map((item) => item.id)).toEqual(["start", "word", "keyword", "inside"]);
  });

  it("never finds a keyword in the middle of it", () => {
    expect(found("apier")).toEqual([]);
  });

  it("needs every word, and takes the group's name only as a help", () => {
    expect(found("notiz drucken")).toEqual(["note: print"]);
    expect(found("drucken blau")).toEqual([]);
    expect(found("diese")).toEqual([]);
  });

  it("finds words of writings without spaces", () => {
    const list = [command("note", "print", "印刷 …", "プリント")];
    expect(sectionsFor(list, "印", [], CONTEXTS)).toHaveLength(1);
    expect(sectionsFor(list, "プリ", [], CONTEXTS)).toHaveLength(1);
  });

  it("shows all in their groups for an empty field, punctuation counts as empty", () => {
    const all = ["note: print desktop heading sky", "general: new arrange blue"];
    expect(found("")).toEqual(all);
    expect(found("  … ")).toEqual(all);
    expect(isBlank(" … ")).toBe(true);
    expect(isBlank("a")).toBe(false);
  });
});

describe("commands only a search names (ADR 0063)", () => {
  const all = [...COMMANDS, { ...command("note", "chapter", "Gehe zu: Papier"), typedOnly: true }];
  const ids = (query: string) =>
    sectionsFor(all, query, [], CONTEXTS).flatMap(({ items }) => items.map((item) => item.id));

  it("stay out of the list of an empty field", () => {
    expect(ids("")).not.toContain("chapter");
    expect(ids("gehe zu papier")).toEqual(["chapter"]);
  });
});

describe("the commands used last", () => {
  it("stand on top of an empty field and nowhere else twice", () => {
    expect(found("", ["new", "print"])).toEqual([
      "recent: new print",
      "note: desktop heading sky",
      "general: arrange blue",
    ]);
    // Typed, they are found as all the others.
    expect(found("drucken", ["print"])).toEqual(["note: print"]);
  });

  it("leaves out what cannot be done now", () => {
    expect(found("", ["gone"])[0]).toBe("note: print desktop heading sky");
  });

  it("keeps the latest first, each once, and only a few", () => {
    expect(withRecent(["a", "b"], "b")).toEqual(["b", "a"]);
    expect(withRecent(["a", "b", "c", "d", "e"], "f")).toEqual(["f", "a", "b", "c", "d"]);
    expect(withRecent([], "a").length).toBeLessThanOrEqual(MAX_RECENT);
  });
});

describe("moving the choice", () => {
  it("wraps at the ends and jumps to them", () => {
    expect(movedChoice(0, 3, "down")).toBe(1);
    expect(movedChoice(2, 3, "down")).toBe(0);
    expect(movedChoice(0, 3, "up")).toBe(2);
    expect(movedChoice(1, 3, "first")).toBe(0);
    expect(movedChoice(1, 3, "last")).toBe(2);
    expect(movedChoice(-1, 0, "down")).toBe(-1);
  });
});
