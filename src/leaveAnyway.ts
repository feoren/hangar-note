// Leaving a note whose text cannot be saved (ADR 0001, "Leaving an unsaved note"). The first try
// keeps the note open and offers to copy its text; a second try within `LEAVE_ANYWAY_MS` leaves
// anyway, as "Quit" does in the backend (`QUIT_ANYWAY_WITHIN`), so a note that can never save
// cannot trap the person on it. Pure: the clock comes in from outside.

export const LEAVE_ANYWAY_MS = 10_000;

/**
 * A try asked for sooner than this after the first one was refused is no second one: the click was
 * on its way before the warning could be seen (a double click, or two notes clicked in a row while
 * the save took its time).
 */
export const WARNING_SEEN_MS = 600;

export interface LeaveAnyway {
  /**
   * A try to leave failed to save. `true`: it is the second within `LEAVE_ANYWAY_MS` of the
   * first, so leave without the text. `false`: the first, so stay and warn. `asked`: when the
   * person asked for this try, where its save may have taken a while (`WARNING_SEEN_MS`).
   */
  refused: (asked?: number) => boolean;
  /** A save worked or the note was left: the next refusal is a first one again. */
  reset: () => void;
}

/**
 * What a try to leave a note does once its flush answered `saved`. `leave`: everything is on disk.
 * `stay`: the note stays open with its warning and "Copy as Markdown", its save tried on.
 * `drop`: the person's second try within `LEAVE_ANYWAY_MS`, so the note goes without its text.
 */
export type LeaveStep = "leave" | "stay" | "drop";

/**
 * The step of one try to leave a private or a shared note. Only the person (`byPerson`) can drop
 * text, and only on the second try; a request from the command line or Hangar always stays, and
 * never counts as a first try either. `asked`: when the try was asked for, taken before its save.
 */
export function leaveStep(
  saved: boolean,
  byPerson: boolean,
  guard: LeaveAnyway,
  asked?: number,
): LeaveStep {
  if (saved) {
    guard.reset();
    return "leave";
  }
  if (!byPerson) return "stay";
  return guard.refused(asked) ? "drop" : "stay";
}

export function createLeaveAnyway(now: () => number = () => Date.now()): LeaveAnyway {
  let refusedAt: number | null = null;
  return {
    refused: (asked) => {
      const at = now();
      // Asked for before the warning was seen: it stays the first try.
      if (refusedAt !== null && asked !== undefined && asked - refusedAt < WARNING_SEEN_MS) {
        refusedAt = at;
        return false;
      }
      if (refusedAt !== null && at - refusedAt >= 0 && at - refusedAt < LEAVE_ANYWAY_MS) {
        refusedAt = null;
        return true;
      }
      refusedAt = at;
      return false;
    },
    reset: () => {
      refusedAt = null;
    },
  };
}
