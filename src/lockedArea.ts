// The locked notes in the notes area (ADR 0053), without React: what the page shows, what it asks
// of the backend and, above all, what it forgets. Every text, title and code of the locked notes
// lives in this one state and in the editor the page draws from it.
//
// Three rules hold everything together:
// - `cover` first takes the last text, then empties the state and has the page drawn anew at once
//   (`commit`, React's flushSync), and only then answers the backend. It answers every time.
// - `epoch` counts the covers and the times the page was left. An answer that was asked for in an
//   earlier epoch is dropped, whatever it holds. The page's parts carry the epoch as their key, so
//   what they keep for themselves (a typed code, a menu, a question) goes with it.
// - Nothing here is ever logged; an error is a code, never a text.

import type { NoteFolder } from "./api";
import type { NoteColor } from "./colors";
import { lineDue } from "./dueDates";
import type * as lockedApi from "./lockedApi";
import type {
  LockedList,
  LockedNote,
  LockedStatus,
  LockedTrashRow,
  Move,
  MoveAnswer,
  Moves,
  PlainKey,
  Remains,
  SetUp,
  Unlocked,
  VaultRow,
} from "./lockedNotes";
import { createInputPulse, createLockedWriter, isLate, type LockedWriter } from "./lockedWriter";
import { nextAutoTitle } from "./notes";
import type { SaveState } from "./saver";

export type LockedBackend = Omit<
  typeof lockedApi,
  | "LOCKED_COVER_EVENT"
  | "LOCKED_CHANGED_EVENT"
  | "onLockedCover"
  | "onLockedChanged"
  | "lockedSetMinutes"
  | "lockedStickyStatus"
  | "lockedStickyUnlock"
  | "lockedStickyOpen"
  | "lockedStickyClose"
>;

/** What runs right now; the page keeps its buttons quiet meanwhile. */
export type LockedBusy = "code" | "device" | "setUp" | "move" | "note" | "other";

/** A private note that is to be locked: it is still readable, so its title may wait here. */
export interface LockTarget {
  folder: NoteFolder;
  id: string;
  title: string;
  /** Tasks with a date are in it: their reminders end. */
  reminders: boolean;
}

export type LockedAsk =
  | { is: "lock"; target: LockTarget }
  | { is: "removeLock" | "purge"; id: string; title: string }
  | { is: "giveUp"; journal: string; left: LeftBy }
  | { is: "bringBack"; scope: string }
  | { is: "allowWriting" | "startOver" | "folderMissing" | "removeHello" };

/** Where a note may be whose way out of the lock is given up. */
export type LeftBy = "gaveUpFormer" | "gaveUpHere" | null;

/** One calm line about what just happened. */
export type LockedTold =
  | "helloAdded"
  | "helloRemoved"
  | "copied"
  | "savedAsCopy"
  | "noImages"
  | "restored"
  | "setUpDone"
  | "gaveUpFormer"
  | "gaveUpHere";

export interface LockedOpened {
  /** Another one, another editor. A save that became a copy keeps it: the text stays. */
  key: number;
  note: LockedNote;
}

export type LockedPanel = null | "versions" | { is: "trash"; rows: LockedTrashRow[] | null };

export interface LockedView {
  epoch: number;
  /** The page is on screen. */
  shown: boolean;
  /** The backend knows that it is: only then may anything of the locked notes show. */
  entered: boolean;
  status: LockedStatus | null;
  session: number | null;
  busy: LockedBusy | null;
  /** The code of what did not work, for lockedTexts.ts. */
  problem: string | null;
  told: LockedTold | null;
  setUp: SetUp | null;
  hello: "offer" | "unconfirmed" | null;
  target: LockTarget | null;
  ask: LockedAsk | null;
  list: LockedList | null;
  query: string;
  /** The ids that match the search, `null` while nothing is searched. */
  hits: readonly string[] | null;
  opened: LockedOpened | null;
  /** The open note is on its way out: nothing more is typed into it. */
  closing: boolean;
  save: SaveState;
  saveProblem: string | null;
  panel: LockedPanel;
  /** What the last "Lock" or "Remove lock" led to. */
  outcome: Move | null;
  /** What stayed after a move was given up. */
  remains: Remains | null;
}

const NOTHING_OPEN = {
  session: null,
  busy: null,
  problem: null,
  told: null,
  setUp: null,
  hello: null,
  target: null,
  ask: null,
  list: null,
  query: "",
  hits: null,
  opened: null,
  closing: false,
  save: "saved",
  saveProblem: null,
  panel: null,
  outcome: null,
  remains: null,
} as const satisfies Partial<LockedView>;

type Answer<T> = { ok: true; value: T } | { ok: false; stale: boolean; code: string };
const STALE = { ok: false, stale: true, code: "" } as const;

/** The backend's code, or one word for anything else. Never the error's own text. */
export const codeOf = (error: unknown): string => (typeof error === "string" ? error : "failed");

export const SEARCH_DELAY_MS = 180;
/** How long the line about a copied text stays: read by then, also by a screen reader. */
export const COPIED_MS = 8_000;

export interface LockedAreaOptions {
  /** Runs `change` and draws what follows from it before it returns (React's flushSync). */
  commit: (change: () => void) => void;
  /** Everything else that may hold a locked text: dictated words, a shown menu. */
  forget: () => void;
  untitledTitles: readonly string[];
}

/** The private notes of the same window, as they are now (`connect`). */
export interface PlainSide {
  /** A private note went away or came back: the notes area reads its list again. */
  onPlainChanged: () => void;
  /** Saves the private note in this window and closes it, before it is locked. */
  releasePlain: (folder: NoteFolder, id: string) => Promise<boolean>;
}

export class LockedArea {
  private view: LockedView = {
    epoch: 0,
    shown: false,
    entered: false,
    status: null,
    ...NOTHING_OPEN,
  };
  private readonly listeners = new Set<() => void>();
  private writer: LockedWriter | null = null;
  /** The session that ended last: a second cover still answers for it. */
  private lastSession: number | null = null;
  private statusTurn = 0;
  private listTurn = 0;
  private openTurn = 0;
  private keys = 0;
  private searchTimer: ReturnType<typeof setTimeout> | null = null;
  /** The page was left: the next visit waits for the backend to know. */
  private leaving: Promise<void> = Promise.resolve();
  /** A note made here and not written in yet; closed empty, it goes again. */
  private blank: string | null = null;
  /** Such a note that a lock came over; it goes once the notes are open again. */
  private leftBlank: string | null = null;
  /** What was typed last on a page that was left, until the backend has it. */
  private parting: string | null = null;
  private copiedTimer: ReturnType<typeof setTimeout> | null = null;
  /**
   * The number of the answer whose text the editor started from. It goes along with every text of
   * it, so that the backend never takes one for typed into a version that was only read since.
   */
  private standing: number | null = null;
  /** One more with every change in the editor. */
  private typed = 0;
  /** `updated` of the open note as the list last had it, `null` after a save from here. */
  private seenUpdated: number | null = null;
  private plain: PlainSide = {
    onPlainChanged: () => undefined,
    releasePlain: () => Promise.resolve(false),
  };
  private readonly pulse = createInputPulse(() => {
    const { session } = this.view;
    if (session !== null) void this.backend.lockedInput(session).catch(() => null);
  });

  constructor(
    private readonly backend: LockedBackend,
    private readonly options: LockedAreaOptions,
  ) {}

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };
  readonly get = (): LockedView => this.view;

  connect(plain: PlainSide): void {
    this.plain = plain;
  }

  private set(patch: Partial<LockedView>): void {
    this.view = { ...this.view, ...patch };
    if (this.view.session !== null) this.lastSession = this.view.session;
    for (const listener of [...this.listeners]) listener();
  }

  /** Asks the backend; an answer of an earlier epoch is stale and holds nothing. */
  private async call<T>(work: () => Promise<T>): Promise<Answer<T>> {
    const { epoch } = this.view;
    try {
      const value = await work();
      return epoch === this.view.epoch ? { ok: true, value } : STALE;
    } catch (error) {
      if (epoch !== this.view.epoch) return STALE;
      if (isLate(error)) {
        this.late();
        return STALE;
      }
      return { ok: false, stale: false, code: codeOf(error) };
    }
  }

  /** `call` with the page busy meanwhile and its problem told. */
  private async act<T>(busy: LockedBusy, work: () => Promise<T>): Promise<Answer<T>> {
    this.set({ busy, problem: null, told: null });
    const answer = await this.call(work);
    if (answer.ok) this.set({ busy: null });
    else if (!answer.stale) this.set({ busy: null, problem: answer.code });
    return answer;
  }

  // ----- Covering ---------------------------------------------------------------------------------

  private stopWriting(): void {
    this.writer?.stop();
    this.writer = null;
    this.blank = null;
    this.seenUpdated = null;
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    this.searchTimer = null;
  }

  /** Every text, title and code goes, and the page is drawn without them before this returns. */
  private empty(patch: Partial<LockedView>, draw = this.options.commit): void {
    this.stopWriting();
    this.statusTurn += 1;
    draw(() => {
      const { status, epoch, session } = this.view;
      this.set({
        ...NOTHING_OPEN,
        epoch: epoch + 1,
        status: status === null ? null : { ...status, phase: "locked", session: null, open: null },
        ...patch,
      });
      // Only what was said into a locked note: a dictation into another note goes on.
      if (session !== null) this.options.forget();
    });
  }

  /** On `locked-cover`, also when everything is covered already: the backend waits for both. */
  readonly cover = (): void => {
    const session = this.view.session ?? this.lastSession;
    const text = this.writer?.text() ?? this.parting;
    const { standing } = this;
    this.parting = null;
    this.leftBlank = this.blank ?? this.leftBlank;
    this.empty({});
    void this.backend.lockedDrawn().catch(() => null);
    if (session !== null)
      void this.backend.lockedHandedOver(session, standing, text).catch(() => null);
    void this.refresh();
  };

  /** A call came too late: the notes are locked already, so nothing of them may stay. */
  private late(): void {
    this.cover();
    this.set({ problem: "late" });
  }

  // ----- The page comes and goes ----------------------------------------------------------------

  /** After every load of the window; the listeners stand already. */
  async start(): Promise<void> {
    // A page loaded anew may still count as not covered, and would stay invisible.
    void this.backend.lockedDrawn().catch(() => null);
    await this.refresh();
  }

  /** "Lock note" of a private note: its question comes as soon as the notes are open. */
  aim(target: LockTarget): void {
    this.set({ target });
    this.askNext();
  }

  async show(): Promise<void> {
    this.set({ shown: true, entered: false, problem: null });
    const { epoch } = this.view;
    await this.leaving;
    if (epoch !== this.view.epoch) return;
    const entered = await this.call(() => this.backend.lockedEnter());
    if (!entered.ok) {
      if (!entered.stale) this.set({ problem: entered.code });
      return;
    }
    this.set({ entered: true });
    await this.refresh();
  }

  /** The page goes from the screen. Closing a note never fails for a disk: the backend keeps it. */
  hide(): void {
    const { session, busy, setUp, hello, opened } = this.view;
    if (!this.view.shown) return;
    const { blank, standing } = this;
    const text = opened === null ? null : (this.writer?.text() ?? null);
    const { status } = this.view;
    // The page is off the screen already: nothing has to be drawn at once.
    this.empty({ shown: false, entered: false, status }, (change) => {
      change();
    });
    if (session !== null) this.parting = text;
    this.leftBlank = blank ?? this.leftBlank;
    const before = this.leaving;
    this.leaving = (async () => {
      await before;
      if (busy === "device") await this.backend.lockedCancelPrompt().catch(() => null);
      if (hello === "unconfirmed") await this.backend.lockedCancelDevice().catch(() => null);
      if (setUp !== null) await this.backend.lockedCancelSetUp().catch(() => null);
      if (session !== null && standing !== null && text !== null) {
        await this.backend.lockedClose(session, standing, text).catch(async (error: unknown) => {
          // Nobody sees this error any more: handed over, the text counts as missing if it is
          // refused again. Locked, the cover handed it over.
          if (isLate(error)) return;
          await this.backend.lockedHandedOver(session, standing, text).catch(() => null);
        });
      }
      this.parting = null;
      if (session !== null && blank !== null) await this.throwAway(session, blank);
      try {
        await this.backend.lockedLeave(session);
      } catch (error) {
        if (!isLate(error)) return;
        // Locked on the way out. The page is empty already; the backend only has to hear it.
        await this.backend.lockedDrawn().catch(() => null);
        await this.backend.lockedLeave(null).catch(() => null);
      }
    })();
  }

  // ----- State --------------------------------------------------------------------------------------

  /** On `locked-changed`, and after everything that changes how things stand. */
  readonly refresh = async (): Promise<void> => {
    const turn = (this.statusTurn += 1);
    let status: LockedStatus;
    try {
      status = await this.backend.lockedStatus();
    } catch (error) {
      if (turn === this.statusTurn) this.set({ problem: codeOf(error) });
      return;
    }
    if (turn !== this.statusTurn) return;
    const { session, busy, setUp } = this.view;
    if (session !== null && status.session !== session) {
      // Locked, or opened anew by a sticky note: what shows belongs to a session that is over.
      this.cover();
      return;
    }
    this.set({ status });
    if (status.settingUp && setUp === null && busy !== "setUp") {
      // Its code is gone with the page that showed it.
      void this.backend.lockedCancelSetUp().catch(() => null);
    }
    // An unlock or a set-up under way brings the session with its own answer.
    if (busy === "code" || busy === "device" || busy === "setUp") return;
    if (!this.view.entered || status.session === null) return;
    if (session === null) {
      this.set({ session: status.session, problem: null });
      this.askNext();
    }
    await this.loadList();
  };

  private setMoves(moves: Moves): void {
    const { status } = this.view;
    if (status === null) return;
    this.set({ status: { ...status, news: { ...status.news, moves } } });
  }

  readonly input = (): void => {
    this.pulse();
  };

  dismiss(): void {
    this.set({ told: null, problem: null });
  }

  /** Read, not only shown: what is told once may go. */
  async newsRead(): Promise<void> {
    this.set({ outcome: null, remains: null });
    await this.call(() => this.backend.lockedNewsRead());
    await this.refresh();
  }

  // ----- Unlocking and set-up -------------------------------------------------------------------------

  async unlockCode(vault: string | null, code: string): Promise<void> {
    const answer = await this.act("code", () => this.backend.lockedUnlockCode(vault, code));
    if (answer.ok) await this.unlocked(answer.value, null);
  }

  /** Only from a click: Windows asks at once. */
  async unlockDevice(vault: string | null): Promise<void> {
    const answer = await this.act("device", () => this.backend.lockedUnlockDevice(vault));
    if (answer.ok) await this.unlocked(answer.value, null);
  }

  cancelPrompt(): void {
    void this.backend.lockedCancelPrompt().catch(() => null);
  }

  private async unlocked(open: Unlocked, hello: LockedView["hello"]): Promise<void> {
    // A state asked for before the notes were open would close them again.
    this.statusTurn += 1;
    this.set({ session: open.session, setUp: null, hello, problem: open.trouble });
    this.askNext();
    await this.refresh();
  }

  /** The note somebody chose to lock, once the notes are open and nothing else is asked. */
  private askNext(): void {
    const { session, hello, target, ask } = this.view;
    if (session === null || hello !== null || target === null || ask !== null) return;
    this.set({ ask: { is: "lock", target }, target: null });
  }

  readonly beginSetUp = (): Promise<void> => this.newCode(false);

  /** "Start over": a folder that is only away right now is asked about first. */
  askStartOver(): void {
    this.ask({ is: folderMissing(this.view.status) ? "folderMissing" : "startOver" });
  }

  /** Only as the answer to its question: the place of the notes so far is given up. */
  async startOver(): Promise<void> {
    if (this.view.ask?.is === "startOver") await this.newCode(true);
  }

  private async newCode(startOver: boolean): Promise<void> {
    this.set({ ask: null });
    const answer = await this.act("setUp", () => this.backend.lockedBeginSetUp(startOver));
    if (answer.ok) this.set({ setUp: answer.value });
  }

  async cancelSetUp(): Promise<void> {
    this.empty({ problem: null });
    await this.backend.lockedCancelSetUp().catch(() => null);
    await this.refresh();
  }

  /** `true` once the code is on the clipboard. */
  async copyCode(): Promise<boolean> {
    const answer = await this.call(() => this.backend.lockedCopyCode());
    if (!answer.ok && !answer.stale) this.set({ problem: answer.code });
    return answer.ok;
  }

  async saveCode(heading: string) {
    const answer = await this.call(() => this.backend.lockedSaveCode(heading));
    if (answer.ok) return answer.value;
    if (!answer.stale) this.set({ problem: answer.code });
    return null;
  }

  async finishSetUp(first: string, second: string): Promise<void> {
    const made = this.view.setUp;
    if (made === null) return;
    const answer = await this.act("setUp", () => this.backend.lockedFinishSetUp(first, second));
    if (answer.ok) {
      await this.unlocked(answer.value, "offer");
      return;
    }
    // Locked in the last step, or tried once more after it: the code may be valid all the same, and
    // nobody may be told to throw it away.
    if (!answer.stale && answer.code === "groups-differ") return;
    await this.refresh();
    const { status, shown, setUp } = this.view;
    if (!shown) return;
    if (status?.home.is === "ready" && status.home.vault === made.vault) {
      this.empty({ told: "setUpDone" });
    } else if (answer.stale) return;
    else if (answer.code === "exists") {
      // Another computer was faster: this set-up ends, and its place shows.
      await this.cancelSetUp();
      this.set({ problem: answer.code });
    } else if (answer.code === "no-set-up" && setUp !== null) {
      // The code on screen is worth nothing any more.
      this.empty({ problem: answer.code });
    }
  }

  // ----- Windows Hello ----------------------------------------------------------------------------------

  offerHello(): void {
    this.set({ hello: "offer", problem: null, told: null });
  }

  /** From a click. Only a device that vouches for its key is taken without another question. */
  async addHello(): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    const prepared = await this.act("device", () => this.backend.lockedPrepareDevice(session));
    if (!prepared.ok) return;
    if (prepared.value === "unconfirmed") this.set({ hello: "unconfirmed" });
    else await this.takeHello(session, false);
  }

  /** "Use Hello anyway", the person's yes after the warning. */
  async addHelloAnyway(): Promise<void> {
    const { session, hello } = this.view;
    if (session !== null && hello === "unconfirmed") await this.takeHello(session, true);
  }

  private async takeHello(session: number, acceptUnconfirmed: boolean): Promise<void> {
    const added = await this.act("device", () =>
      this.backend.lockedAddDevice(session, acceptUnconfirmed),
    );
    if (added.ok) this.set({ hello: null, told: "helloAdded" });
    else if (added.stale) return;
    else {
      // The key made for it is used up; "Use Windows Hello" makes a new one.
      this.set({ hello: added.code === "device-hardware-unconfirmed" ? "unconfirmed" : "offer" });
      return;
    }
    this.askNext();
    await this.refresh();
  }

  codeOnly(): void {
    const { hello } = this.view;
    this.set({ hello: null, problem: null });
    if (hello === "unconfirmed") void this.backend.lockedCancelDevice().catch(() => null);
    this.askNext();
  }

  askRemoveHello(): void {
    this.ask({ is: "removeHello" });
  }

  /** Only as the answer to its question: without the code every locked note would be lost. */
  async removeHello(): Promise<void> {
    const { session, ask } = this.view;
    if (session === null || ask?.is !== "removeHello") return;
    this.set({ ask: null });
    const answer = await this.act("other", () => this.backend.lockedRemoveDevice(session));
    if (answer.ok) this.set({ told: "helloRemoved" });
    await this.refresh();
  }

  // ----- The list --------------------------------------------------------------------------------------------

  private async loadList(): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    const turn = (this.listTurn += 1);
    const answer = await this.call(() => this.backend.lockedList(session));
    if (turn !== this.listTurn) return;
    if (!answer.ok) {
      if (!answer.stale) this.set({ problem: answer.code });
      return;
    }
    this.set({ list: answer.value });
    if (this.leftBlank !== null) {
      await this.clearLeftBlank(session, answer.value);
      if (turn !== this.listTurn) return;
    }
    if (this.view.hits !== null) void this.runSearch();
    await this.followOutside();
  }

  /** Another computer wrote the open note, and nothing typed here waits: it is read again. */
  private async followOutside(): Promise<void> {
    const { session, opened, list, busy } = this.view;
    const row = list?.rows.find((each) => each.id === opened?.note.id);
    if (session === null || opened === null || row === undefined) return;
    const seen = this.seenUpdated;
    this.seenUpdated = row.updated;
    if (seen === null || seen === row.updated || busy !== null) return;
    const { writer, openTurn, typed } = this;
    if (writer === null || writer.pending()) return;
    const answer = await this.call(() => this.backend.lockedOpen(session, opened.note.id));
    if (!answer.ok) {
      if (!answer.stale) this.set({ problem: answer.code });
      return;
    }
    // Typed, closed or opened anew meanwhile: what is here now goes on, under its own number.
    if (writer !== this.writer || openTurn !== this.openTurn || typed !== this.typed) return;
    // The same words, only another version: the editor keeps its cursor and its undo history.
    if (answer.value.text === writer.text()) {
      this.standing = answer.value.opening;
      this.patchNote(answer.value);
    } else this.showNote(session, answer.value);
  }

  /**
   * A new note a lock came over while it was still empty. The backend looks whether it is still as
   * it was made, untouched here and on every other PC.
   */
  private async clearLeftBlank(session: number, list: LockedList): Promise<void> {
    const row = list.rows.find((each) => each.id === this.leftBlank);
    this.leftBlank = null;
    if (row === undefined || row.onDesktop || this.view.opened?.note.id === row.id) return;
    const gone = await this.call(() => this.backend.lockedDiscardBlank(session, row.id));
    if (gone.ok && gone.value) await this.loadList();
  }

  search(query: string): void {
    this.set({ query, ...(query.trim() === "" ? { hits: null } : {}) });
    if (this.searchTimer !== null) clearTimeout(this.searchTimer);
    this.searchTimer = null;
    if (query.trim() === "") return;
    this.searchTimer = setTimeout(() => {
      this.searchTimer = null;
      void this.runSearch();
    }, SEARCH_DELAY_MS);
  }

  private async runSearch(): Promise<void> {
    const { session, query } = this.view;
    if (session === null || query.trim() === "") return;
    const answer = await this.call(() => this.backend.lockedSearch(session, query));
    if (this.view.query !== query) return;
    if (answer.ok) this.set({ hits: answer.value });
    else if (!answer.stale) this.set({ problem: answer.code });
  }

  // ----- The open note ------------------------------------------------------------------------------------------

  /** The text in the editor now, also while the page shows the earlier versions instead. */
  readonly text = (): string => this.writer?.text() ?? "";
  readonly change = (text: string): void => {
    this.blank = null;
    if (text !== this.text()) this.typed += 1;
    this.writer?.change(text);
  };

  async open(id: string): Promise<void> {
    if (this.view.opened?.note.id === id && this.view.panel === null) return;
    if (await this.closeNote()) await this.read(id);
  }

  private async read(id: string): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    const turn = (this.openTurn += 1);
    this.set({ busy: "note", problem: null });
    const answer = await this.call(() => this.backend.lockedOpen(session, id));
    if (turn !== this.openTurn || (!answer.ok && answer.stale)) return;
    this.set({ busy: null });
    if (!answer.ok) {
      this.set({ problem: answer.code });
      return;
    }
    this.showNote(session, answer.value);
  }

  private showNote(session: number, note: LockedNote): void {
    this.writer?.stop();
    const standing = () => this.standing ?? note.opening;
    this.standing = note.opening;
    // Another PC wrote in it: it is no empty new note any more.
    if (note.text !== "") this.blank = null;
    this.writer = createLockedWriter({
      text: note.text,
      draft: (text) => this.backend.lockedDraft(session, standing(), text),
      save: (text) => this.backend.lockedSave(session, standing(), text),
      onState: (save, error) => {
        this.set({ save, saveProblem: save === "failed" ? codeOf(error) : null });
      },
      onSaved: (saved, text) => {
        this.seenUpdated = null;
        if (saved.is === "saved-as-copy") {
          this.patchNote({ id: saved.id });
          this.set({ told: "savedAsCopy" });
          void this.loadList();
        }
        void this.followFirstLine(text);
      },
      onLate: () => {
        this.late();
      },
    });
    this.seenUpdated = this.view.list?.rows.find((row) => row.id === note.id)?.updated ?? null;
    this.keys += 1;
    this.set({
      opened: { key: this.keys, note },
      closing: false,
      panel: null,
      save: "saved",
      saveProblem: null,
    });
  }

  private patchNote(patch: Partial<LockedNote>): void {
    const { opened } = this.view;
    if (opened !== null) this.set({ opened: { ...opened, note: { ...opened.note, ...patch } } });
  }

  /** A new note is called after its first line, as every other note. */
  private async followFirstLine(text: string): Promise<void> {
    const { opened } = this.view;
    if (opened === null) return;
    const title = nextAutoTitle(
      { title: opened.note.title, autoTitled: false },
      text,
      this.options.untitledTitles,
    );
    if (title !== null) await this.rename(opened.note.id, title);
  }

  /** Saves and closes the open note; `false` when it stays open. */
  async closeNote(): Promise<boolean> {
    const { session, opened } = this.view;
    if (session === null) return false;
    this.openTurn += 1;
    if (opened === null) return true;
    const standing = this.standing ?? opened.note.opening;
    // Read only before the text is taken: nothing typed after it could be lost.
    this.options.commit(() => {
      this.set({ closing: true });
    });
    const { writer, blank } = this;
    const text = writer?.pending() === true ? writer.text() : null;
    const answer = await this.act("note", () => this.backend.lockedClose(session, standing, text));
    if (!answer.ok) {
      if (!answer.stale) this.set({ closing: false });
      return false;
    }
    this.stopWriting();
    const { list } = this.view;
    const thrown = blank === opened.note.id;
    this.set({
      opened: null,
      closing: false,
      panel: null,
      save: "saved",
      saveProblem: null,
      // Its row goes along at once, or the focus would land on it just before it is gone. If it
      // stays after all, the list below brings it back.
      ...(thrown && list !== null
        ? { list: { ...list, rows: list.rows.filter((row) => row.id !== blank) } }
        : {}),
    });
    if (thrown) await this.throwAway(session, blank);
    if (this.view.session !== session) return false;
    await this.loadList();
    return this.view.session === session;
  }

  /** Nothing was written in it here: no empty note stays, unless another PC did write. */
  private async throwAway(session: number, id: string): Promise<void> {
    try {
      await this.backend.lockedDiscardBlank(session, id);
    } catch {
      // It stays as an empty note then; nothing is lost.
    }
  }

  async create(title: string, color: NoteColor): Promise<void> {
    const { session } = this.view;
    if (session === null || !(await this.closeNote())) return;
    const made = await this.act("note", () => this.backend.lockedCreate(session, title, "", color));
    if (!made.ok) return;
    this.set({ query: "", hits: null });
    await this.read(made.value);
    if (this.view.opened?.note.id === made.value && this.text() === "") this.blank = made.value;
    await this.loadList();
  }

  /**
   * The note meant by `id` once its text is saved. A save may have moved the text of the open note
   * into a second one, and `id` is somebody else's then. `null`: not saved, so nothing is done.
   */
  private async savedId(session: number, id: string): Promise<string | null> {
    const { opened } = this.view;
    if (opened?.note.id !== id) return id;
    const flushed = await this.writer?.flush();
    if (flushed !== true || this.view.session !== session) return null;
    return this.view.opened?.note.id ?? null;
  }

  async rename(named: string, title: string): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    this.blank = null;
    const id = await this.savedId(session, named);
    if (id === null) return;
    const answer = await this.call(() => this.backend.lockedRename(session, id, title));
    if (answer.ok) {
      this.seenUpdated = null;
      if (this.view.opened?.note.id === id) this.patchNote({ title });
      await this.loadList();
    } else if (!answer.stale) this.set({ problem: answer.code });
  }

  async recolor(named: string, color: NoteColor): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    this.blank = null;
    const id = await this.savedId(session, named);
    if (id === null) return;
    const answer = await this.call(() => this.backend.lockedSetColor(session, id, color));
    if (answer.ok) {
      this.seenUpdated = null;
      if (this.view.opened?.note.id === id) this.patchNote({ color });
      await this.loadList();
    } else if (!answer.stale) this.set({ problem: answer.code });
  }

  /** An older state or one of two: taken as it is, and written on from here. */
  async accept(): Promise<void> {
    const { session, opened } = this.view;
    if (session === null || opened === null) return;
    const { id, version } = opened.note;
    const answer = await this.act("note", () => this.backend.lockedAccept(session, id, version));
    if (!answer.ok) return;
    await this.read(id);
    await this.loadList();
  }

  async copy(text: string): Promise<boolean> {
    const { session } = this.view;
    if (session === null) return false;
    const answer = await this.call(() => this.backend.lockedCopy(session, text));
    if (answer.ok) {
      this.set({ told: "copied", problem: null });
      if (this.copiedTimer !== null) clearTimeout(this.copiedTimer);
      this.copiedTimer = setTimeout(() => {
        if (this.view.told === "copied") this.set({ told: null });
      }, COPIED_MS);
    } else if (!answer.stale) this.set({ problem: answer.code });
    return answer.ok;
  }

  imagesRefused(): void {
    this.set({ told: "noImages" });
  }

  async delete(id: string): Promise<void> {
    await this.withClosed(id, (session, note) => this.backend.lockedDelete(session, note));
  }

  async toDesktop(id: string): Promise<void> {
    await this.withClosed(id, (session, note) => this.backend.lockedToDesktop(session, note));
  }

  private async withClosed(
    named: string,
    work: (session: number, id: string) => Promise<unknown>,
  ): Promise<void> {
    const { session } = this.view;
    this.set({ ask: null });
    if (session === null) return;
    const id = await this.closed(session, named);
    if (id === null) return;
    await this.act("note", () => work(session, id));
    await this.loadList();
  }

  /** The note meant by `named`, closed if it was open (`savedId`); `null` when it stays open. */
  private async closed(session: number, named: string): Promise<string | null> {
    if (this.view.opened?.note.id !== named) return named;
    this.blank = null;
    // Read only from here on: what closing it saves would be told to nobody.
    this.options.commit(() => {
      this.set({ closing: true });
    });
    const id = await this.savedId(session, named);
    if (id === null) {
      this.set({ closing: false });
      return null;
    }
    return (await this.closeNote()) ? id : null;
  }

  // ----- Trash and earlier versions ---------------------------------------------------------------------------------

  async showTrash(): Promise<void> {
    if (!(await this.closeNote())) return;
    this.set({ panel: { is: "trash", rows: null } });
    await this.loadTrash();
  }

  private async loadTrash(): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    const answer = await this.call(() => this.backend.lockedTrash(session));
    const { panel } = this.view;
    if (panel === null || panel === "versions") return;
    if (answer.ok) this.set({ panel: { is: "trash", rows: answer.value } });
    else if (!answer.stale) this.set({ problem: answer.code });
  }

  async restore(id: string): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    const answer = await this.act("other", () => this.backend.lockedRestore(session, id));
    if (answer.ok) this.set({ told: "restored" });
    await this.loadTrash();
    await this.loadList();
  }

  async purge(id: string): Promise<void> {
    const { session } = this.view;
    this.set({ ask: null });
    if (session === null) return;
    await this.act("other", () => this.backend.lockedPurge(session, id));
    await this.loadTrash();
  }

  async showVersions(): Promise<void> {
    const flushed = await this.writer?.flush();
    if (flushed === true && this.view.opened !== null) this.set({ panel: "versions", told: null });
  }

  closePanel(): void {
    this.set({ panel: null, problem: null });
  }

  /** For the page of the earlier versions: rejects once the answer may not show any more. */
  async versions() {
    const { session, opened } = this.view;
    if (session === null || opened === null) throw new Error("closed");
    const { id, title, version } = opened.note;
    const answer = await this.call(() => this.backend.lockedVersions(session, id));
    if (!answer.ok) throw new Error("no versions");
    return { ...answer.value, title, text: this.text(), version, onDesktop: false };
  }

  async versionText(version: string): Promise<string> {
    const { session, opened } = this.view;
    if (session === null || opened === null) throw new Error("closed");
    const { id } = opened.note;
    const answer = await this.call(() => this.backend.lockedReadVersion(session, id, version));
    if (!answer.ok) throw new Error("no version");
    return answer.value;
  }

  async restoreVersion(version: string): Promise<"done" | "changed" | "failed"> {
    const { session, opened } = this.view;
    if (session === null || opened === null) return "failed";
    const { id } = opened.note;
    const answer = await this.act("note", () =>
      this.backend.lockedRestoreVersion(session, id, version),
    );
    if (!answer.ok) return answer.code === "changed" ? "changed" : "failed";
    await this.read(answer.value.is === "saved" ? id : answer.value.id);
    if (answer.value.is === "saved-as-copy") this.set({ told: "savedAsCopy" });
    await this.loadList();
    return "done";
  }

  // ----- Locking, unlocking a note and the rare states ---------------------------------------------------------------------

  ask(ask: LockedAsk | null): void {
    this.set({ ask, problem: null });
  }

  /** After the person's yes. The backend saves and closes the note's windows first. */
  async lockNote(folder: NoteFolder, id: string): Promise<void> {
    this.set({ ask: null });
    const released = await this.call(() => this.plain.releasePlain(folder, id));
    if (!released.ok) return;
    if (!released.value) {
      this.set({ problem: "not-saved" });
      return;
    }
    await this.move((session) => this.backend.lockedLockNote(session, folder, id));
  }

  async removeLock(named: string): Promise<void> {
    const { session } = this.view;
    this.set({ ask: null });
    if (session === null) return;
    const id = await this.closed(session, named);
    if (id === null) return;
    await this.move((now) => this.backend.lockedRemoveLock(now, id));
  }

  private async move(work: (session: number) => Promise<MoveAnswer>): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    const answer = await this.act("move", () => work(session));
    if (answer.ok) {
      // An error does not mean that nothing happened: how things stand counts.
      this.setMoves(answer.value.moves);
      this.set({ outcome: answer.value.moved, problem: answer.value.error });
    }
    this.plain.onPlainChanged();
    await this.refresh();
  }

  async resumeMoves(): Promise<void> {
    const answer = await this.act("move", () => this.backend.lockedResumeMoves());
    if (answer.ok) {
      this.setMoves(answer.value);
      this.set({ outcome: null });
    }
    this.plain.onPlainChanged();
    await this.refresh();
  }

  askGiveUp(journal: string): void {
    this.ask({ is: "giveUp", journal, left: this.leftBy(journal) });
  }

  /** On its way out the note may have arrived already: it is readable then. */
  private leftBy(journal: string): LeftBy {
    const { status } = this.view;
    const move = status?.news.moves.open.find((one) => one.journal === journal);
    if (status === null || move?.way !== "unlock") return null;
    const { home } = status;
    return home.is === "ready" && home.vault === move.vault ? "gaveUpHere" : "gaveUpFormer";
  }

  async giveUp(journal: string): Promise<void> {
    this.set({ ask: null });
    const left = this.leftBy(journal);
    const answer = await this.act("move", () => this.backend.lockedDiscard(journal));
    if (answer.ok) {
      this.set({ remains: answer.value, outcome: null, told: left });
      if (left !== null) this.plain.onPlainChanged();
    }
    await this.refresh();
  }

  async bringBack(scope: string, title: string): Promise<void> {
    this.set({ ask: null });
    await this.act("move", () => this.backend.lockedBringBack(scope, title));
    this.plain.onPlainChanged();
    await this.refresh();
  }

  async discardRecords(): Promise<void> {
    await this.act("move", () => this.backend.lockedDiscardDamaged());
    await this.refresh();
  }

  async keepPlain(key: PlainKey): Promise<void> {
    await this.act("move", () => this.backend.lockedAcceptPlain(key));
    await this.refresh();
  }

  async reinstate(): Promise<void> {
    const { session } = this.view;
    if (session === null) return;
    await this.act("other", () => this.backend.lockedReinstate(session));
    await this.refresh();
  }

  async allowWriting(): Promise<void> {
    const { session } = this.view;
    this.set({ ask: null });
    if (session === null) return;
    await this.act("other", () => this.backend.lockedAllowWriting(session));
    await this.refresh();
  }

  lockNow(): void {
    void this.backend.lockedLock().catch((error: unknown) => {
      this.set({ problem: codeOf(error) });
    });
  }
}

// ----- What the page shows, from the state -----------------------------------------------------------

export type LockedScreen =
  "loading" | "failed" | "intro" | "code" | "hello" | "unlock" | "closed" | "unwatched" | "open";

/**
 * Without an empty place nobody knows here: a set-up that did not end left it. Only while there is
 * no place for new notes it counts, since a sync may have brought it from the first PC.
 */
const placesThere = (status: LockedStatus): VaultRow[] =>
  status.vaults.filter(
    (row) => row.trust !== "unknown" || row.notes > 0 || status.home.is === "none",
  );

/** Set up elsewhere and not here yet: it is opened with its code before anything new is set up. */
export const setUpElsewhere = (status: LockedStatus): boolean =>
  status.home.is === "none" && placesThere(status).length > 0;

/** The places that open here, the one for new notes first. */
export function placesToOpen(status: LockedStatus): VaultRow[] {
  const usable = placesThere(status).filter((row) => row.state === "usable");
  return [
    ...usable.filter((row) => row.trust === "home"),
    ...usable.filter((row) => row.trust !== "home"),
  ];
}

export function lockedScreen(view: LockedView): LockedScreen {
  const { status } = view;
  if (!view.entered || status === null) return view.problem === null ? "loading" : "failed";
  if (view.setUp !== null) return "code";
  if (view.session !== null) return view.hello === null ? "open" : "hello";
  if (!status.watched) return "unwatched";
  if (placesToOpen(status).length > 0) return "unlock";
  return status.home.is === "none" && placesThere(status).length === 0 ? "intro" : "closed";
}

/** Whether a note shows in the list's place or beside it; says nothing about which one. */
export const lockedNoteShown = (view: LockedView): boolean =>
  view.opened !== null && view.panel === null && lockedScreen(view) === "open";

/** The place that is open now. */
export const openPlace = (status: LockedStatus | null): VaultRow | null =>
  status?.vaults.find((row) => row.vault === status.open) ?? null;

/** A place opened for reading only: nothing in it is written, whatever the page offers elsewhere. */
export const writableHere = (status: LockedStatus | null): boolean => {
  const trust = openPlace(status)?.trust;
  return (trust === "home" || trust === "writable") && status?.news.vaultFileChanged !== true;
};

/** Notes in places other than the open one and the one for new notes, which count nowhere else. */
export const notesElsewhere = (status: LockedStatus): number =>
  placesThere(status)
    .filter((row) => row.trust !== "home" && row.vault !== status.open)
    .reduce((sum, row) => sum + row.notes, 0);

/** The folder of the notes is not there now: a drive, or a sync still under way. */
export const folderMissing = (status: LockedStatus | null): boolean =>
  status !== null &&
  ((status.home.is === "trouble" && status.home.code === "no-vault") ||
    status.vaults.some((row) => row.trust === "home" && row.state === "missing"));

/** Whether an open task of the text has a date: its reminders end once the note is locked. */
export const hasReminders = (text: string): boolean =>
  text.split("\n").some((line) => lineDue(line) !== null && !/\[[xX]\]/.test(line));
