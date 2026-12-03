// A read the window repeats on its own, such as the project's branch on every focus (ADR 0027):
// one at a time, and at most one start per `gapMs`. A request while one runs, or before the gap
// has passed, is not dropped: one more read follows once allowed, so the last change is seen.

export interface GatedRead {
  /** Asks for a read: now if allowed, else once, as soon as allowed. */
  request: () => void;
  /** No further read starts; a planned one is cancelled. */
  stop: () => void;
}

export function gatedRead(read: () => Promise<unknown>, gapMs: number): GatedRead {
  let running = false;
  let wanted = false;
  let stopped = false;
  let last = Number.NEGATIVE_INFINITY;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const request = () => {
    if (stopped) return;
    if (running) {
      wanted = true;
      return;
    }
    const wait = last + gapMs - Date.now();
    if (wait > 0) {
      timer ??= setTimeout(() => {
        timer = undefined;
        request();
      }, wait);
      return;
    }
    running = true;
    last = Date.now();
    void read()
      .catch(() => undefined)
      .finally(() => {
        running = false;
        if (wanted) {
          wanted = false;
          request();
        }
      });
  };

  const stop = () => {
    stopped = true;
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
  };

  return { request, stop };
}
