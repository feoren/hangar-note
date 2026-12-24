import { describe, expect, it } from "vitest";

import { lineDue, parseRule, ruleWord, stripDue, type Rule } from "./dueDates";
import { isPastTurn, nextDate, roll, setRepeat, setTime, tickAtLine, untickOffsets } from "./recur";
import cases from "./repeat.cases.json";

function rule(word: string): Rule {
  const found = parseRule(word.slice(1));
  if (found === null) throw new Error(word);
  return found;
}

describe("times and repeat words (shared cases with the core)", () => {
  it.each(cases.lines.map((entry) => [entry.line, entry] as const))("%s", (line, entry) => {
    const mark = lineDue(line);
    expect(mark?.date ?? null).toBe(entry.due);
    expect(mark?.time ?? null).toBe(entry.time);
    expect(mark?.repeat == null ? null : ruleWord(mark.repeat)).toBe(entry.repeat);
  });

  it("takes date, time and repeat word out of a task's words", () => {
    expect(stripDue("call @2026-12-28 09:00 @weekly Anna")).toBe("call Anna");
    expect(stripDue("@daily water @2026-12-28")).toBe("water");
  });
});

describe("nextDate (shared cases with the core)", () => {
  it.each(cases.next)("$date $word on $today", ({ date, word, today, next, then }) => {
    const found = nextDate(date, rule(word), today);
    expect(found?.date ?? null).toBe(next);
    expect(found === null ? null : ruleWord(found.rule)).toBe(then);
  });
});

describe("roll (shared cases with the core)", () => {
  it.each(cases.ticks)("$name", ({ text, line, today, result }) => {
    expect(roll(text, line, today)?.text ?? null).toBe(result);
  });

  it("does not multiply when a finished turn is unticked and ticked again", () => {
    const first = tickAtLine("- [ ] a @2026-12-24 @daily", 0, "2026-12-24").text;
    const unticked = tickAtLine(first, 1, "2026-12-24");
    expect(unticked.text).toBe("- [ ] a @2026-12-25 @daily\n- [ ] a @2026-12-24");
    expect(tickAtLine(unticked.text, 1, "2026-12-24").text).toBe(first);
  });
});

describe("finished turns (shared cases with the core)", () => {
  it.each(cases.pastTurns)("$text", ({ text, kept }) => {
    const lines = text.split("\n");
    expect(lines.map((_, at) => at).filter((at) => isPastTurn(lines, at))).toEqual(kept);
  });

  it("leaves them ticked when every box is unticked", () => {
    const text = "- [ ] a @2026-12-31 @weekly\r\n- [x] a @2026-12-24\r\n- [x] other";
    expect(untickOffsets(text)).toEqual([text.lastIndexOf("x]")]);
  });
});

describe("what the suggestions write", () => {
  const at = (line: string) => [line.lastIndexOf("@"), line.length] as const;

  it("puts a time beside the date, in place of the old one", () => {
    const line = "- [ ] a @2026-12-28 @";
    expect(setTime(line, ...at(line), "09:00")?.line).toBe("- [ ] a @2026-12-28 09:00");
    const again = "- [ ] a @2026-12-28 09:00 b @";
    expect(setTime(again, ...at(again), "12:00")?.line).toBe("- [ ] a @2026-12-28 12:00 b");
    const none = "- [ ] a @";
    expect(setTime(none, ...at(none), "09:00")).toBeNull();
  });

  it("writes a repeat word, with today where the task has no date", () => {
    const line = "- [ ] a @";
    expect(setRepeat(line, ...at(line), "weekly", "2026-12-24")).toEqual({
      line: "- [ ] a @2026-12-24 @weekly",
      cursor: 27,
    });
    const dated = "- [ ] a @2026-12-28 @";
    expect(setRepeat(dated, ...at(dated), "daily", "2026-12-24").line).toBe(
      "- [ ] a @2026-12-28 @daily",
    );
    const other = "- [ ] a @2026-12-28 @daily @";
    expect(setRepeat(other, ...at(other), "yearly", "2026-12-24").line).toBe(
      "- [ ] a @2026-12-28 @yearly",
    );
  });
});
