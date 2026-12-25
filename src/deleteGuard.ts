// For lists whose rows are deleted with one click: the next row moves up to the same place, so the
// second click of a double click would delete that one too, and "Undo" only takes back the last.

/** Windows' double click time as it comes; a slower second click is meant. */
export const DOUBLE_CLICK_MS = 500;

export interface DeleteGuard {
  /** Before a delete: `false` while one runs and shortly after it, when the click is an echo. */
  begin: () => boolean;
  /** The delete is done or failed, and the rows are about to move. */
  end: () => void;
}

export function createDeleteGuard(now: () => number = () => performance.now()): DeleteGuard {
  let running = false;
  let quietUntil = -Infinity;
  return {
    begin: () => {
      if (running || now() < quietUntil) return false;
      running = true;
      return true;
    },
    end: () => {
      running = false;
      quietUntil = now() + DOUBLE_CLICK_MS;
    },
  };
}
