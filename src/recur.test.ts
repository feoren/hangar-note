import { describe, expect, it } from "vitest";

import { lineDue, parseRule, ruleWord, stripDue, type Rule } from "./dueDates";
import { nextDate, pastTurns, roll, setRepeat, setTime, tickAtLine, untickOffsets } from "./recur";
import { taskMarkOffset, tickedMarkOffsets } from "./noteText";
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
    expect([...pastTurns(lines)]).toEqual(kept);
  });

  it("leaves them ticked when every box is unticked", () => {
    const text = "- [ ] a @2026-12-31 @weekly\r\n- [x] a @2026-12-24\r\n- [x] other";
    expect(untickOffsets(text)).toEqual([text.lastIndexOf("x]")]);
  });
});

describe("unticking a large note", () => {
  // The definition, read back line by line: what a finished turn is, too slow for a large note.
  const walk = (lines: string[], at: number): boolean => {
    const depth = (line: string) => line.length - line.replace(/^[ \t]+/, "").length;
    const words = (line: string) => {
      const box = taskMarkOffset(line);
      return box === null
        ? null
        : stripDue(line.slice(box + 2))
            .trim()
            .replace(/\s+/g, " ");
    };
    const line = lines[at] ?? "";
    const own = lineDue(line);
    if (own === null || own.repeat !== null) return false;
    for (let index = at - 1; index >= 0; index -= 1) {
      const other = lines[index] ?? "";
      if (other.trim() === "" || depth(other) < depth(line)) return false;
      if (depth(other) > depth(line)) continue;
      if (words(other) !== words(line)) return false;
      const found = lineDue(other);
      if (found !== null && found.repeat !== null) return true;
      const box = taskMarkOffset(other);
      if (found === null || box === null || other[box] === " ") return false;
    }
    return false;
  };

  it("finds the same finished turns as the walk back through the lines", () => {
    const pool = [
      "- [ ] a @2026-12-24 @weekly",
      "- [x] a @2026-12-17",
      "- [x] a @2026-12-10",
      "- [ ] a @2026-12-03",
      "- [x] a",
      "- [x] b @2026-12-17",
      "  - [x] a @2026-12-17",
      "  - [ ] a @2026-12-24 @daily",
      "    text",
      "a @2026-12-17 @daily",
      "text",
      "",
    ];
    let seed = 7;
    const next = () => (seed = (seed * 48271) % 2147483647);
    for (let round = 0; round < 400; round += 1) {
      const lines = Array.from({ length: 14 }, () => pool[next() % pool.length] ?? "");
      const text = lines.join("\n");
      const all = lines.map((_, at) => at);
      expect([...pastTurns(lines)]).toEqual(all.filter((at) => walk(lines, at)));
      const kept = tickedMarkOffsets(text).filter(
        (at) => !walk(lines, text.slice(0, at).split("\n").length - 1),
      );
      expect(untickOffsets(text)).toEqual(kept);
    }
  });

  it.each(["- [x] a\n", "- [x] a @2026-12-24\n", "- [x] a @2026-12-24\n    text\n"])(
    "takes one pass over 512 KiB of %j",
    (unit) => {
      const text = unit.repeat(Math.ceil((512 * 1024) / unit.length));
      const start = performance.now();
      expect(untickOffsets(text).length).toBeGreaterThan(1000);
      // Generous: a walk per line takes about a minute here.
      expect(performance.now() - start).toBeLessThan(4000);
    },
    30_000,
  );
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
