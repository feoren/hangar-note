import { describe, expect, it } from "vitest";

import { moveDue } from "./moveDue";

const plain = { due: "2026-12-28", time: null, repeat: null };

describe("moveDue", () => {
  it("changes only the date, keeping time, repeat word and line endings", () => {
    const text = "# List\r\n- [ ] Call  Anna @2026-12-28 09:00 @monthly:31  now\r\nend\r\n";
    const task = {
      due: "2026-12-28",
      time: "09:00",
      repeat: { repeat: "monthly", day: 31 } as const,
    };
    expect(moveDue(text, 1, task, "2027-01-04")).toBe(
      "# List\r\n- [ ] Call  Anna @2027-01-04 09:00 @monthly:31  now\r\nend\r\n",
    );
  });

  it("keeps the Obsidian form and changes the date that counts", () => {
    const text = "- [ ] a @2026-01-01 \u{1F4C5} 2026-12-28";
    expect(moveDue(text, 0, plain, "2026-12-30")).toBe("- [ ] a @2026-01-01 \u{1F4C5} 2026-12-30");
  });

  it.each([
    ["another date", "- [ ] a @2026-12-29", 0],
    ["a ticked task", "- [x] a @2026-12-28", 0],
    ["no task", "a @2026-12-28", 0],
    ["a task in a code block", "```\n- [ ] a @2026-12-28\n```", 1],
    ["a line that is gone", "- [ ] a @2026-12-28", 4],
    ["a time that was added", "- [ ] a @2026-12-28 09:00", 0],
    ["a repeat word that was added", "- [ ] a @2026-12-28 @daily", 0],
  ])("refuses %s", (_, text, line) => {
    expect(moveDue(text, line, plain, "2026-12-30")).toBeNull();
  });

  it("refuses a day that does not exist", () => {
    expect(moveDue("- [ ] a @2026-12-28", 0, plain, "2027-02-29")).toBeNull();
  });
});
