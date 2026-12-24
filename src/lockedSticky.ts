// One locked note on the desktop (ADR 0053), without React. The same three rules as in the notes
// area (lockedArea.ts): cover first and draw it at once, answer every cover, drop every answer that
// was asked for before it. The window never knows more than its own note, and covered not even that.

import type * as lockedApi from "./lockedApi";
import { codeOf, COPIED_MS } from "./lockedArea";
import type { LockedNote, LockedStickyStatus } from "./lockedNotes";
import { createInputPulse, createLockedWriter, isLate, type LockedWriter } from "./lockedWriter";
import type { SaveState } from "./saver";

export type StickyBackend = Pick<
  typeof lockedApi,
  | "lockedStickyStatus"
  | "lockedStickyUnlock"
  | "lockedStickyOpen"
  | "lockedStickyClose"
  | "lockedDraft"
  | "lockedSave"
  | "lockedHandedOver"
  | "lockedDrawn"
  | "lockedInput"
  | "lockedCopy"
  | "lockedLock"
  | "lockedCancelPrompt"
>;

export interface StickyView {
  epoch: number;
  status: LockedStickyStatus | null;
  /** `null`: covered. */
  note: LockedNote | null;
  /** Another one, another editor. */
  key: number;
  /** On its way from the desktop: nothing more is typed into it. */
  closing: boolean;
  save: SaveState;
  busy: boolean;
  problem: string | null;
  told: "copied" | "savedAsCopy" | "noImages" | null;
}

const COVERED = {
  note: null,
  closing: false,
  save: "saved",
  busy: false,
  problem: null,
  told: null,
} as const satisfies Partial<StickyView>;

export interface LockedStickyOptions {
  /** Runs `change` and draws what follows from it before it returns (React's flushSync). */
  commit: (change: () => void) => void;
  /** Hello does not open them here: the code is typed in the notes area. */
  openHub: () => void;
}

/** Hello is of no use then; the code opens the notes, and its field is in the notes area. */
const NEEDS_CODE: readonly string[] = [
  "no-device-slot",
  "device-slot-outdated",
  "device-key-gone",
  "device-not-set-up",
  "access-changed",
  "unconfirmed",
];

export class LockedSticky {
  private view: StickyView = { epoch: 0, status: null, key: 0, ...COVERED };
  private readonly listeners = new Set<() => void>();
  private writer: LockedWriter | null = null;
  private lastSession: number | null = null;
  /** The number of the answer whose text the editor started from (lockedArea.ts). */
  private standing: number | null = null;
  /** One more with every change in the editor. */
  private typed = 0;
  private turn = 0;
  private copiedTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly pulse = createInputPulse(() => {
    const { note } = this.view;
    if (note !== null) void this.backend.lockedInput(note.session).catch(() => null);
  });

  constructor(
    private readonly backend: StickyBackend,
    private readonly options: LockedStickyOptions,
  ) {}

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  readonly get = (): StickyView => this.view;

  private set(patch: Partial<StickyView>): void {
    this.view = { ...this.view, ...patch };
    if (this.view.note !== null) this.lastSession = this.view.note.session;
    for (const listener of [...this.listeners]) listener();
  }

  readonly cover = (): void => {
    const session = this.view.note?.session ?? this.lastSession;
    const text = this.writer?.text() ?? null;
    const { standing } = this;
    this.writer?.stop();
    this.writer = null;
    this.turn += 1;
    this.options.commit(() => {
      this.set({ ...COVERED, epoch: this.view.epoch + 1, status: null });
    });
    void this.backend.lockedDrawn().catch(() => null);
    if (session !== null)
      void this.backend.lockedHandedOver(session, standing, text).catch(() => null);
    void this.refresh();
  };

  private late(): void {
    this.cover();
    this.set({ problem: "late" });
  }

  /** What went wrong, unless the window was covered since: then nothing of it counts. */
  private failed(epoch: number, error: unknown): void {
    if (epoch !== this.view.epoch) return;
    if (isLate(error)) this.late();
    else this.set({ busy: false, problem: codeOf(error) });
  }

  async start(): Promise<void> {
    // A page loaded anew may still count as not covered, and would stay invisible.
    void this.backend.lockedDrawn().catch(() => null);
    await this.refresh();
  }

  /** On `locked-changed`: opened, locked or written elsewhere. */
  readonly refresh = async (): Promise<void> => {
    const turn = (this.turn += 1);
    const { epoch } = this.view;
    try {
      const status = await this.backend.lockedStickyStatus();
      if (turn !== this.turn) return;
      const { note } = this.view;
      if (note !== null && (status.session !== note.session || status.otherVault)) {
        this.cover();
        return;
      }
      this.set({ status });
      if (status.session === null || status.otherVault) return;
      // What was typed here goes first; its save tells about a change elsewhere.
      if (this.writer?.pending() === true) return;
      const { typed } = this;
      const read = await this.backend.lockedStickyOpen(status.session);
      // Typed meanwhile, also if it is saved by now: the editor goes on under its own number.
      if (turn !== this.turn || typed !== this.typed) return;
      const { note: shown } = this.view;
      if (shown?.id === read.id && this.writer?.text() === read.text) {
        // Saved from here: the editor keeps its cursor and its undo history.
        this.standing = read.opening;
        this.set({ note: read });
        return;
      }
      this.show(read);
    } catch (error) {
      if (turn === this.turn) this.failed(epoch, error);
    }
  };

  private show(note: LockedNote): void {
    this.writer?.stop();
    const standing = () => this.standing ?? note.opening;
    this.standing = note.opening;
    this.writer = createLockedWriter({
      text: note.text,
      draft: (text) => this.backend.lockedDraft(note.session, standing(), text),
      save: (text) => this.backend.lockedSave(note.session, standing(), text),
      onState: (save, error) => {
        this.set({ save, problem: save === "failed" ? codeOf(error) : null });
      },
      onSaved: (saved) => {
        const { note: shown } = this.view;
        if (saved.is !== "saved-as-copy" || shown === null) return;
        this.set({ note: { ...shown, id: saved.id }, told: "savedAsCopy" });
      },
      onLate: () => {
        this.late();
      },
    });
    this.set({ note, key: this.view.key + 1, save: "saved", busy: false, problem: null });
  }

  /** Only from a click: Windows asks at once. */
  async unlock(): Promise<void> {
    if (this.view.busy) return;
    const { epoch } = this.view;
    this.set({ busy: true, problem: null });
    try {
      await this.backend.lockedStickyUnlock();
      if (epoch !== this.view.epoch) return;
      this.set({ busy: false });
      await this.refresh();
    } catch (error) {
      if (epoch === this.view.epoch && NEEDS_CODE.includes(codeOf(error))) {
        this.set({ busy: false });
        this.options.openHub();
      } else this.failed(epoch, error);
    }
  }

  cancelPrompt(): void {
    void this.backend.lockedCancelPrompt().catch(() => null);
  }

  readonly text = (): string => this.writer?.text() ?? "";
  readonly change = (text: string): void => {
    if (text !== this.text()) this.typed += 1;
    this.writer?.change(text);
  };
  readonly input = (): void => {
    this.pulse();
  };

  async copy(text: string): Promise<boolean> {
    const { note, epoch } = this.view;
    if (note === null) return false;
    try {
      await this.backend.lockedCopy(note.session, text);
      if (epoch !== this.view.epoch) return false;
      this.set({ told: "copied", problem: null });
      if (this.copiedTimer !== null) clearTimeout(this.copiedTimer);
      this.copiedTimer = setTimeout(() => {
        if (this.view.told === "copied") this.set({ told: null });
      }, COPIED_MS);
      return true;
    } catch (error) {
      this.failed(epoch, error);
      return false;
    }
  }

  imagesRefused(): void {
    this.set({ told: "noImages" });
  }

  lockNow(): void {
    const { epoch } = this.view;
    void this.backend.lockedLock().catch((error: unknown) => {
      this.failed(epoch, error);
    });
  }

  /** Takes the note from the desktop: the backend saves it and closes the window. */
  async close(): Promise<void> {
    const { note } = this.view;
    // Read only before the text is taken: nothing typed after it could be lost.
    this.options.commit(() => {
      this.set({ closing: true });
    });
    const text = this.writer?.pending() === true ? this.writer.text() : null;
    try {
      await this.backend.lockedStickyClose(note?.session ?? null, this.standing, text);
    } catch (error) {
      if (!isLate(error)) {
        this.set({ closing: false, problem: codeOf(error) });
        return;
      }
      // Locked meanwhile: covered it closes without a text, which the cover handed over.
      this.cover();
      await this.backend.lockedStickyClose(null, null, null).catch((again: unknown) => {
        this.set({ closing: false, problem: codeOf(again) });
      });
    }
  }
}
