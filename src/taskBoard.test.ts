import { describe, expect, it } from "vitest";

import { addCard, cardsOf, editCard, moveCard, tickSubtask } from "./taskBoard";

const TEXT = [
  "# Trip",
  "- [ ] pack @2026-12-30",
  "  - [x] socks",
  "  - [ ] charger",
  "- [ ] book train #doing",
  "- [x] passport",
  "```",
  "- [ ] in code",
  "```",
  "Notes below",
].join("\n");

const TODAY = "2026-12-26";

/** The lines that differ, as `index: new`. */
const changed = (before: string, after: string) =>
  after
    .split("\n")
    .flatMap((line, at) => (line === before.split("\n")[at] ? [] : [`${String(at)}: ${line}`]));

describe("the cards of a note", () => {
  it("are its tasks by column, with subtasks and due dates, code left out", () => {
    const cards = cardsOf(TEXT);
    expect(cards.map((card) => [card.title, card.column])).toEqual([
      ["pack", "open"],
      ["book train", "doing"],
      ["passport", "done"],
    ]);
    expect(cards[0]?.due?.date).toBe("2026-12-30");
    expect(cards[0]?.subtasks.map((sub) => [sub.title, sub.done])).toEqual([
      ["socks", true],
      ["charger", false],
    ]);
  });

  it("takes a task under a plain list item as its own card", () => {
    expect(cardsOf("- list\n  - [ ] inner").map((card) => card.title)).toEqual(["inner"]);
  });

  it("counts a ticked task as done whatever word it ends with", () => {
    expect(cardsOf("- [x] a #doing")[0]).toMatchObject({ column: "done", title: "a" });
  });
});

describe("a change on the board", () => {
  it("changes only the card's line", () => {
    expect(changed(TEXT, moveCard(TEXT, 1, "doing", TODAY).text)).toEqual([
      "1: - [ ] pack @2026-12-30 #doing",
    ]);
    expect(changed(TEXT, moveCard(TEXT, 4, "open", TODAY).text)).toEqual(["4: - [ ] book train"]);
    expect(changed(TEXT, moveCard(TEXT, 4, "done", TODAY).text)).toEqual(["4: - [x] book train"]);
    expect(changed(TEXT, moveCard(TEXT, 5, "doing", TODAY).text)).toEqual([
      "5: - [ ] passport #doing",
    ]);
    expect(changed(TEXT, tickSubtask(TEXT, 3, TODAY).text)).toEqual(["3:   - [x] charger"]);
    expect(moveCard(TEXT, 1, "open", TODAY).text).toBe(TEXT);
    expect(moveCard(TEXT, 0, "done", TODAY).text).toBe(TEXT);
  });

  it("keeps CRLF line ends", () => {
    expect(moveCard("- [ ] a\r\n- [ ] b\r\n", 0, "doing", TODAY).text).toBe(
      "- [ ] a #doing\r\n- [ ] b\r\n",
    );
  });

  it("gives a repeating task its next turn without the word", () => {
    const moved = moveCard("- [ ] water @2026-12-26 @weekly #doing", 0, "done", TODAY);
    expect(moved.next).toBe("2027-01-02");
    expect(moved.text).not.toContain("#doing");
  });

  it("edits the words and keeps box and column", () => {
    expect(changed(TEXT, editCard(TEXT, 4, "  buy  tickets "))).toEqual([
      "4: - [ ] buy tickets #doing",
    ]);
    expect(editCard(TEXT, 4, "  ")).toBe(TEXT);
  });

  it("adds a card after the last one, else at the end", () => {
    expect(addCard(TEXT, "doing", "visa").split("\n")[6]).toBe("- [ ] visa #doing");
    expect(addCard(TEXT, "done", "visa").split("\n")[6]).toBe("- [x] visa");
    expect(addCard("1. [ ] a\n2. [ ] b\n  detail\n\ntext", "open", "c")).toBe(
      "1. [ ] a\n2. [ ] b\n  detail\n3. [ ] c\n\ntext",
    );
    expect(addCard("Intro", "open", "c")).toBe("Intro\n\n- [ ] c");
    expect(addCard("", "open", "c")).toBe("- [ ] c");
    expect(addCard("- [ ] a\n", "open", "c")).toBe("- [ ] a\n- [ ] c\n");
  });
});

describe("#doing anywhere in a task line", () => {
  it("counts before a date and in the middle, and leaves the line once", () => {
    for (const line of ["- [ ] a #doing @2026-12-30", "- [ ] #doing a @2026-12-30"]) {
      const [card] = cardsOf(line);
      expect([card?.column, card?.title, card?.due?.date]).toEqual(["doing", "a", "2026-12-30"]);
      expect(moveCard(line, 0, "open", TODAY).text).toBe("- [ ] a @2026-12-30");
      expect(moveCard(line, 0, "doing", TODAY).text).toBe(line);
    }
    expect(editCard("- [ ] a", 0, "b #doing c")).toBe("- [ ] b c");
  });

  it("is a word of its own and no inline code", () => {
    for (const line of ["- [ ] type `a #doing b`", "- [ ] #doings", "- [ ] a#doing"]) {
      expect(cardsOf(line)[0]?.column).toBe("open");
      expect(moveCard(line, 0, "doing", TODAY).text).toBe(`${line} #doing`);
    }
  });

  it("is found in a line of blanks without stalling", () => {
    const line = `- [ ] a${" ".repeat(80_000)}b`;
    const started = performance.now();
    expect(cardsOf(line)[0]?.column).toBe("open");
    moveCard(line, 0, "doing", TODAY);
    expect(performance.now() - started).toBeLessThan(1500);
  });
});

describe("three backticks around words in a line", () => {
  it("open no code block", () => {
    expect(cardsOf("```npm i```\n- [ ] next").map((card) => card.title)).toEqual(["next"]);
  });
});
