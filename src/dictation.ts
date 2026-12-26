// Local dictation in a window (ADR 0049): the backend's answers, how a transcript goes into the
// text, and the one recording a window can have. The rules of who may record and what is kept are
// the backend's (crates/hangar-note-core/src/dictation).

import { createLeaveAnyway } from "./leaveAnyway";
import type { DictationKey } from "./shortcuts";

export type DictationModel = "base" | "small";

/** Automatic, or one of the languages the app speaks. */
export const DICTATION_LANGUAGES = [
  "auto",
  "de",
  "el",
  "en",
  "es",
  "fr",
  "it",
  "ja",
  "pl",
  "pt",
  "ru",
  "tr",
  "zh",
] as const;
export type DictationLanguage = (typeof DICTATION_LANGUAGES)[number];

export const DICTATION_MODELS: readonly DictationModel[] = ["base", "small"];

/** Rust `DictationPrefs` (dictation.json). */
export interface DictationPrefs {
  enabled: boolean;
  key: DictationKey;
  model: DictationModel;
  language: DictationLanguage;
}

/** Until the backend answered: off, so no key and no button does anything. */
export const DICTATION_OFF: DictationPrefs = {
  enabled: false,
  key: "controlRight",
  model: "base",
  language: "auto",
};

/** Rust `DictationState`. */
export type DictationState =
  | { kind: "notInstalled" }
  | { kind: "downloading"; model: DictationModel; progress: number }
  | { kind: "ready" }
  | { kind: "busy" }
  | { kind: "unsupported" };

export interface DictationModelInfo {
  id: DictationModel;
  bytes: number;
  installed: boolean;
  /** Hangar's file: used from there, never removed here. */
  shared: boolean;
}

export interface DictationStatus {
  state: DictationState;
  models: DictationModelInfo[];
  /** Host the models come from, named in the consent question. */
  source: string;
  microphone: boolean;
}

/** Until the backend answered: no download offered, and no "no microphone" either. */
export const EMPTY_DICTATION_STATUS: DictationStatus = {
  state: { kind: "busy" },
  models: [],
  source: "huggingface.co",
  microphone: true,
};

/** Rust `Outcome`: how one recording ended. */
export type DictationOutcome =
  | { kind: "text"; id: number; text: string }
  | { kind: "nothing"; id: number }
  | { kind: "failed"; id: number; reason: "permissionDenied" | "recognition" };

/** The input level, 0 to 1; anything else counts as silence. */
export function parseLevel(value: unknown): number {
  return typeof value === "number" && Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0;
}

// ---- Into the text ------------------------------------------------------------------------------

/** Scripts written without spaces between words. */
const UNSPACED =
  /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\u3000-\u303f\uff00-\uffef]/u;
/** After these no space is wanted: openers, and a quote that just opened. */
const OPENS = /[([{„«¿¡/]$|(^|\s)["'“‘]$/u;
/** Before these no space is wanted. */
const CLOSES = /^[,.;:!?)\]}»…、。，．！？：；）」』]/u;
const WORD_START = /^[\p{L}\p{N}]/u;

/**
 * The transcript as it goes between `before` and `after` (the text just around the cursor or the
 * selection it replaces): a space where two words would otherwise touch, none after an opening
 * bracket, before punctuation or between characters of a script without spaces.
 */
export function dictationInsert(before: string, after: string, transcript: string): string {
  const text = transcript.trim();
  if (text === "") return "";
  const last = Array.from(before).at(-1) ?? "";
  const first = Array.from(text)[0] ?? "";
  const final = Array.from(text).at(-1) ?? "";
  const next = Array.from(after)[0] ?? "";
  const lead =
    last !== "" &&
    !/\s/u.test(last) &&
    !OPENS.test(before) &&
    !CLOSES.test(text) &&
    !(UNSPACED.test(last) && UNSPACED.test(first));
  const trail = WORD_START.test(next) && !(UNSPACED.test(final) && UNSPACED.test(next));
  return `${lead ? " " : ""}${text}${trail ? " " : ""}`;
}

// ---- One window's recording ---------------------------------------------------------------------

/** The note a dictation began in. */
export interface DictationTarget {
  /**
   * Writes the text at the cursor of that note. `false`: the window shows another note by now, or
   * this one cannot be written; then the text is kept for the person to copy.
   */
  insert: (text: string) => boolean;
  /** Where the recording indicator hangs. */
  anchor: () => Element | null;
}

/** The note a window could dictate into right now, `null` for none. */
export type TargetProvider = () => DictationTarget | null;

export interface DictationBackend {
  start: () => Promise<number>;
  stop: () => Promise<unknown>;
  cancel: () => Promise<unknown>;
  take: () => Promise<DictationOutcome[]>;
}

export type DictationProblem =
  | "notInstalled"
  | "noMicrophone"
  | "permissionDenied"
  | "microphone"
  | "recognition"
  | "busy"
  | "unsupported";

export interface DictationView {
  prefs: DictationPrefs;
  mode: "idle" | "recording" | "transcribing";
  anchor: Element | null;
  /** A recording that did not start or brought nothing, for a short notice. */
  problem: DictationProblem | null;
  /** A text whose note was gone when it came: kept in memory until copied or dismissed. */
  kept: string | null;
}

interface Running {
  target: DictationTarget;
  /** The recording's id, `null` when the start failed. */
  id: Promise<number | null>;
  opened: boolean;
  stopped: boolean;
  done: Promise<DictationEnd>;
  end: (how: DictationEnd) => void;
}

/**
 * How a recording ended. `written`: its words are in the note, or kept for copying. `failed` and
 * `timeout`: what was said did not become text.
 */
export type DictationEnd = "written" | "nothing" | "failed" | "timeout";

/**
 * How long a window that closes waits for its text, at most: above the backend's own limit for a
 * recognition, so this one only ends a wait whose answer got lost.
 */
export const FINISH_LIMIT_MS = 70_000;

function problemOf(error: unknown): DictationProblem {
  switch (error) {
    case "notInstalled":
    case "noMicrophone":
    case "permissionDenied":
    case "microphone":
    case "busy":
    case "unsupported":
      return error;
    default:
      return "microphone";
  }
}

/**
 * The recording of one window: it begins with a target, and its text goes to that target or
 * nowhere else. Commands go to the backend one after the other, so a stop never overtakes its
 * start.
 */
export class Dictation {
  private view: DictationView = {
    prefs: DICTATION_OFF,
    mode: "idle",
    anchor: null,
    problem: null,
    kept: null,
  };
  private readonly listeners = new Set<() => void>();
  private readonly targets: TargetProvider[] = [];
  private running: Running | null = null;
  private queue: Promise<unknown> = Promise.resolve();
  /** A window that was kept open once for spoken words may go when asked again. */
  private readonly leaving = createLeaveAnyway();

  constructor(private readonly backend: DictationBackend) {}

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  readonly get = (): DictationView => this.view;

  private show(patch: Partial<DictationView>): void {
    this.view = { ...this.view, ...patch };
    for (const listener of this.listeners) listener();
  }

  /** The newest provider wins (a shared note's page over the notes area behind it). */
  register(provider: TargetProvider): () => void {
    this.targets.push(provider);
    return () => {
      const at = this.targets.lastIndexOf(provider);
      if (at >= 0) this.targets.splice(at, 1);
    };
  }

  setPrefs(prefs: DictationPrefs): void {
    if (!prefs.enabled) this.discard();
    this.show({ prefs });
  }

  private send(command: () => Promise<unknown>): Promise<unknown> {
    const sent = this.queue.then(command);
    this.queue = sent.catch(() => undefined);
    return sent;
  }

  /** Starts a recording for the note that can be written now; `false` when nothing started. */
  press(): boolean {
    if (!this.view.prefs.enabled || this.running !== null) return false;
    let target: DictationTarget | null = null;
    for (let at = this.targets.length - 1; at >= 0 && target === null; at -= 1) {
      target = this.targets[at]?.() ?? null;
    }
    if (target === null) return false;
    let end: (how: DictationEnd) => void = () => undefined;
    const done = new Promise<DictationEnd>((resolve) => {
      end = resolve;
    });
    const running: Running = {
      target,
      id: Promise.resolve(null),
      opened: false,
      stopped: false,
      done,
      end,
    };
    this.running = running;
    this.show({ problem: null });
    running.id = this.send(() => this.backend.start()).then(
      (id) => {
        running.opened = true;
        if (this.running === running) this.refresh();
        return typeof id === "number" ? id : null;
      },
      (error: unknown) => {
        if (this.running === running) {
          this.over(running);
          this.show({ problem: problemOf(error) });
        }
        return null;
      },
    );
    return true;
  }

  private refresh(): void {
    const running = this.running;
    if (running === null) this.show({ mode: "idle", anchor: null });
    else if (running.opened) {
      this.show({
        mode: running.stopped ? "transcribing" : "recording",
        anchor: running.target.anchor(),
      });
    }
  }

  private over(running: Running, how: DictationEnd = "nothing"): void {
    if (this.running === running) this.running = null;
    running.end(how);
    this.refresh();
  }

  /** The key went up, the button was pressed again or the window lost the focus. */
  release(): void {
    const running = this.running;
    if (running === null || running.stopped) return;
    running.stopped = true;
    this.refresh();
    void running.id
      .then((id) => (id === null ? null : this.send(() => this.backend.stop())))
      .catch(() => undefined);
  }

  /** The backend ended recording `id` itself (its time limit, the window left). */
  async stopped(id: number): Promise<void> {
    const running = this.running;
    if (running === null || (await running.id) !== id) return;
    if (this.running !== running || running.stopped) return;
    running.stopped = true;
    this.refresh();
  }

  /** The key became part of a shortcut, or the person cancelled: nothing is written. */
  discard(): void {
    const running = this.running;
    if (running === null) return;
    this.over(running);
    void running.id
      .then((id) => (id === null ? null : this.send(() => this.backend.cancel())))
      .catch(() => undefined);
  }

  toggle(): void {
    if (this.running === null) this.press();
    else this.release();
  }

  /** The backend says an outcome waits. */
  async collect(): Promise<void> {
    const outcomes = await this.backend.take().catch(() => []);
    for (const outcome of outcomes) {
      const running = this.running;
      if (running === null || (await running.id) !== outcome.id) continue;
      if (outcome.kind === "failed") {
        this.show({ problem: outcome.reason });
        this.over(running, "failed");
      } else if (outcome.kind === "text") {
        if (!running.target.insert(outcome.text)) this.keep(outcome.text);
        this.over(running, "written");
      } else {
        this.over(running);
      }
    }
  }

  /** Added to what is kept already: one text never replaces another. */
  private keep(text: string): void {
    const kept = this.view.kept;
    this.show({ kept: kept === null ? text : `${kept}\n${text}` });
  }

  /**
   * Ends the recording and waits until its text is written: before a window closes or a note
   * without any other text is left. `null` when nothing runs, so no caller waits for nothing.
   */
  finishing(): Promise<DictationEnd> | null {
    const running = this.running;
    if (running === null) return null;
    this.release();
    return new Promise((resolve) => {
      const late = setTimeout(() => {
        // The answer got lost: said so, and the next try does not wait for it again.
        this.discard();
        this.show({ problem: "recognition" });
        resolve("timeout");
      }, FINISH_LIMIT_MS);
      void running.done.then((how) => {
        clearTimeout(late);
        resolve(how);
      });
    });
  }

  /**
   * Before a window says it saved: `false` while spoken words would go with it, because they did
   * not become text or are only kept for copying. At once when nothing runs.
   */
  settle(): boolean | Promise<boolean> {
    const spoken = this.finishing();
    const clear = () => this.view.kept === null;
    if (spoken === null) return clear();
    return spoken.then((how) => how !== "failed" && how !== "timeout" && clear());
  }

  /** As [`settle`], for a window the person closes: asked a second time, it goes. */
  mayClose(): boolean | Promise<boolean> {
    const asked = Date.now();
    const decide = (settled: boolean) => {
      if (!settled) return this.leaving.refused(asked);
      this.leaving.reset();
      return true;
    };
    const settled = this.settle();
    return typeof settled === "boolean" ? decide(settled) : settled.then(decide);
  }

  /** Forgets that a window was kept open once; for tests. */
  forget(): void {
    this.leaving.reset();
  }

  dismissProblem(): void {
    this.show({ problem: null });
  }

  dismissKept(): void {
    this.show({ kept: null });
  }
}
