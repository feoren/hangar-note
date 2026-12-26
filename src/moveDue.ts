// Moving a task's due date to another day (ADR 0062): only the date's ten characters change, so
// the time, the repeat word, the form of the date and every other byte of the note stay. Pure.

import { lineDue, parseIso } from "./dueDates";
import { forEachLine, taskMarkOffset } from "./noteText";
import type { TaskItem } from "./openTasks";

/**
 * `text` with the task on line `at` due on `day`; `null` when that line is not the open task the
 * page showed (no task, ticked, in a code block, another date, time or repeat word) or `day` is no
 * day, so a move never lands on another line.
 */
export function moveDue(
  text: string,
  at: number,
  task: Pick<TaskItem, "due" | "time" | "repeat">,
  day: string,
): string | null {
  if (task.due === null || parseIso(day) === null) return null;
  const box = { open: false };
  forEachLine(text, (line, index) => {
    if (index !== at) return;
    const mark = taskMarkOffset(line);
    box.open = mark !== null && line[mark] === " ";
  });
  if (!box.open) return null;
  const lines = text.split("\n");
  const raw = lines[at];
  if (raw === undefined) return null;
  const mark = lineDue(raw.replace(/\r$/, ""));
  if (
    mark === null ||
    mark.date !== task.due ||
    mark.time !== task.time ||
    (mark.repeat?.repeat ?? null) !== (task.repeat?.repeat ?? null)
  ) {
    return null;
  }
  lines[at] = raw.slice(0, mark.dateAt) + day + raw.slice(mark.dateAt + 10);
  return lines.join("\n");
}
