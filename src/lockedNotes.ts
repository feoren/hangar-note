// What the backend answers about the locked private notes (ADR 0053; `locked/views.rs` in the
// core), checked before a window uses it. An answer that is not what the backend promises is
// `null`. A title, a text and the recovery code never reach an error or a log from here.

import { isNoteColor, type NoteColor } from "./colors";
import { isNoteId, parseVersion, parseVersionRows } from "./sharedNotes";
import type { VersionRow } from "./versions";

const PHASES = ["locked", "unlocking", "unlocked", "locking"] as const;
const VAULT_KINDS = ["usable", "newer-format", "damaged", "missing"] as const;
const TRUSTS = ["home", "writable", "read-only", "unknown"] as const;
const FRESHNESS = ["current", "older", "conflict"] as const;
const HARDWARE = ["confirmed", "unconfirmed"] as const;
const WAYS = ["lock", "unlock"] as const;

export type LockedPhase = (typeof PHASES)[number];
export type VaultKind = (typeof VAULT_KINDS)[number];
export type VaultTrust = (typeof TRUSTS)[number];
/** Anything but `current` is shown read only until the person accepts it. */
export type Freshness = (typeof FRESHNESS)[number];
export type Hardware = (typeof HARDWARE)[number];
export type MoveWay = (typeof WAYS)[number];

export type LockedHome =
  { is: "none" } | { is: "ready"; vault: string } | { is: "trouble"; code: string };

export interface VaultRow {
  vault: string;
  state: VaultKind;
  trust: VaultTrust;
  notes: number;
  /** Windows Hello opens it on this computer. */
  device: boolean;
}

/** What stays readable after a note was locked. Counts only; nothing of it is deleted. */
export interface LeftBehind {
  links: number;
  images: number;
  unclearTrash: number;
  setAside: number;
  versions: number;
}

export type MoveOutcome =
  | { is: "done"; left: LeftBehind }
  | { is: "not-finished" | "both-kept" | "called-off" | "waiting" }
  | { is: "stopped"; code: string };

/** A private note: its folder's key and its id. */
export interface PlainKey {
  scope: string;
  id: string;
}

export interface Move {
  /** Names the move for `lockedDiscard`. */
  journal: string;
  way: MoveWay;
  scope: string;
  note: string;
  locked: string;
  /** The locked note's vault: only its code carries a waiting move on. */
  vault: string;
  outcome: MoveOutcome;
}

export interface Moves {
  open: Move[];
  ended: Move[];
  /** Records of moves nobody can read. */
  damaged: number;
  /** Hidden plaintext without a record. */
  stranded: { scope: string; files: number }[];
  /** Locked notes whose plaintext came back from outside. */
  reappeared: PlainKey[];
  error: string | null;
}

export interface LockedNews {
  charactersMissing: boolean;
  textsLost: number;
  waitingForDisk: boolean;
  recovered: number;
  vaultFileChanged: boolean;
  /** Rescued text comes back once new notes may go into the open vault. */
  rescuedWaiting: boolean;
  moves: Moves;
}

export interface LockedStatus {
  phase: LockedPhase;
  session: number | null;
  open: string | null;
  home: LockedHome;
  vaults: VaultRow[];
  notes: number;
  minutes: number;
  watched: boolean;
  settingUp: boolean;
  news: LockedNews;
}

export interface Unlocked {
  session: number;
  vault: string;
  /** Rescued texts were not brought back; why. */
  trouble: string | null;
  news: LockedNews;
}

export interface SetUp {
  code: string;
  /** The two groups to type back, counted from 0. */
  asked: [number, number];
  /** The new vault. Once it is the home, the set-up went through, whatever its end answered. */
  vault: string;
}

export type CodeFile = { is: "saved"; path: string } | { is: "cancelled" | "not-there" };

export interface LockedRow {
  id: string;
  title: string;
  created: number;
  updated: number;
  color: NoteColor;
  freshness: Freshness;
  onDesktop: boolean;
}

export interface LockedList {
  rows: LockedRow[];
  damaged: number;
  newer: number;
  foreign: number;
  misplaced: string[];
}

export interface LockedNote {
  session: number;
  /** Names this answer's text. It goes along with every text typed into it. */
  opening: number;
  id: string;
  title: string;
  text: string;
  color: NoteColor;
  created: number;
  updated: number;
  version: string;
  freshness: Freshness;
}

export type LockedSaved = { is: "saved" } | { is: "saved-as-copy"; id: string };

export interface LockedTrashRow {
  id: string;
  title: string;
  deletedAt: number;
  color: NoteColor;
  /** Not deleted here: somebody moved the file into the trash. */
  moved: boolean;
}

export interface LockedVersions {
  enabled: boolean;
  versions: VersionRow[];
}

export interface MoveAnswer {
  moved: Move | null;
  /** An error does not mean that nothing happened: `moves` is how things stand. */
  error: string | null;
  moves: Moves;
}

export interface LockedStickyStatus {
  phase: LockedPhase;
  session: number | null;
  /** The notes that are open are other ones: this one stays covered. */
  otherVault: boolean;
  charactersMissing: boolean;
}

export interface Remains {
  versions: number;
  trash: number;
  temps: number;
}

// ----- Reading ----------------------------------------------------------------------------------

type Fields = Record<string, unknown>;

/** Thrown inside this module only; its text names no value. */
class Unexpected extends Error {}

function fail(): never {
  throw new Unexpected("not what the backend promises");
}

/** `read`'s answer, or `null` where the value is not what it says. */
function parser<T>(read: (value: unknown) => T): (value: unknown) => T | null {
  return (value) => {
    try {
      return read(value);
    } catch (error) {
      if (error instanceof Unexpected) return null;
      throw error;
    }
  };
}

function isFields(value: unknown): value is Fields {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const fields = (value: unknown): Fields => (isFields(value) ? value : fail());
const string = (value: unknown): string => (typeof value === "string" ? value : fail());
const boolean = (value: unknown): boolean => (typeof value === "boolean" ? value : fail());
const list = <T>(value: unknown, read: (item: unknown) => T): T[] =>
  Array.isArray(value) ? value.map(read) : fail();
const orNull = <T>(value: unknown, read: (value: unknown) => T): T | null =>
  value === null ? null : read(value);

/** A count, a time in milliseconds or a session number. */
const number = (value: unknown): number =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : fail();

const one = <T extends string>(value: unknown, known: readonly T[]): T =>
  known.find((each) => each === value) ?? fail();

const id = (value: unknown): string => (isNoteId(value) ? value : fail());
const color = (value: unknown): NoteColor => (isNoteColor(value) ? value : fail());

/** A vault: letters, digits and hyphens, nothing that could name a path. */
const NAME = /^[0-9a-z-]{1,64}$/;
const name = (value: unknown): string => {
  const text = string(value);
  return NAME.test(text) ? text : fail();
};

const readHome = (value: unknown): LockedHome => {
  const home = fields(value);
  switch (home.is) {
    case "none":
      return { is: "none" };
    case "ready":
      return { is: "ready", vault: name(home.vault) };
    case "trouble":
      return { is: "trouble", code: string(home.code) };
    default:
      return fail();
  }
};

const readVault = (value: unknown): VaultRow => {
  const row = fields(value);
  return {
    vault: name(row.vault),
    state: one(row.state, VAULT_KINDS),
    trust: one(row.trust, TRUSTS),
    notes: number(row.notes),
    device: boolean(row.device),
  };
};

const readOutcome = (value: unknown): MoveOutcome => {
  const outcome = fields(value);
  if (outcome.is === "done") {
    const left = fields(outcome.left);
    return {
      is: "done",
      left: {
        links: number(left.links),
        images: number(left.images),
        unclearTrash: number(left.unclearTrash),
        setAside: number(left.setAside),
        versions: number(left.versions),
      },
    };
  }
  if (outcome.is === "stopped") return { is: "stopped", code: string(outcome.code) };
  return { is: one(outcome.is, ["not-finished", "both-kept", "called-off", "waiting"] as const) };
};

const readMove = (value: unknown): Move => {
  const move = fields(value);
  return {
    journal: string(move.journal),
    way: one(move.way, WAYS),
    scope: string(move.scope),
    note: string(move.note),
    locked: string(move.locked),
    vault: name(move.vault),
    outcome: readOutcome(move.outcome),
  };
};

const readKey = (value: unknown): PlainKey => {
  const key = fields(value);
  return { scope: string(key.scope), id: string(key.id) };
};

const readMoves = (value: unknown): Moves => {
  const moves = fields(value);
  return {
    open: list(moves.open, readMove),
    ended: list(moves.ended, readMove),
    damaged: number(moves.damaged),
    stranded: list(moves.stranded, (item) => {
      const stranded = fields(item);
      return { scope: string(stranded.scope), files: number(stranded.files) };
    }),
    reappeared: list(moves.reappeared, readKey),
    error: orNull(moves.error, string),
  };
};

const readNews = (value: unknown): LockedNews => {
  const news = fields(value);
  return {
    charactersMissing: boolean(news.charactersMissing),
    textsLost: number(news.textsLost),
    waitingForDisk: boolean(news.waitingForDisk),
    recovered: number(news.recovered),
    vaultFileChanged: boolean(news.vaultFileChanged),
    rescuedWaiting: boolean(news.rescuedWaiting),
    moves: readMoves(news.moves),
  };
};

export const parseLockedStatus = parser((value): LockedStatus => {
  const status = fields(value);
  return {
    phase: one(status.phase, PHASES),
    session: orNull(status.session, number),
    open: orNull(status.open, name),
    home: readHome(status.home),
    vaults: list(status.vaults, readVault),
    notes: number(status.notes),
    minutes: number(status.minutes),
    watched: boolean(status.watched),
    settingUp: boolean(status.settingUp),
    news: readNews(status.news),
  };
});

export const parseUnlocked = parser((value): Unlocked => {
  const unlocked = fields(value);
  return {
    session: number(unlocked.session),
    vault: name(unlocked.vault),
    trouble: orNull(unlocked.trouble, string),
    news: readNews(unlocked.news),
  };
});

export const parseSetUp = parser((value): SetUp => {
  const setUp = fields(value);
  const [first, second, ...more] = list(setUp.asked, number);
  if (first === undefined || second === undefined || more.length > 0 || first === second) fail();
  const code = string(setUp.code);
  return code === "" ? fail() : { code, asked: [first, second], vault: name(setUp.vault) };
});

export const parseCodeFile = parser((value): CodeFile => {
  const file = fields(value);
  return file.is === "saved"
    ? { is: "saved", path: string(file.path) }
    : { is: one(file.is, ["cancelled", "not-there"] as const) };
});

export const parseHardware = parser((value): Hardware => one(fields(value).hardware, HARDWARE));

export const parseLockedList = parser((value): LockedList => {
  const listing = fields(value);
  return {
    rows: list(listing.rows, (item): LockedRow => {
      const row = fields(item);
      return {
        id: id(row.id),
        title: string(row.title),
        created: number(row.created),
        updated: number(row.updated),
        color: color(row.color),
        freshness: one(row.freshness, FRESHNESS),
        onDesktop: boolean(row.onDesktop),
      };
    }),
    damaged: number(listing.damaged),
    newer: number(listing.newer),
    foreign: number(listing.foreign),
    misplaced: list(listing.misplaced, id),
  };
});

export const parseGone = parser(boolean);

export const parseLockedNote = parser((value): LockedNote => {
  const note = fields(value);
  return {
    session: number(note.session),
    opening: number(note.opening),
    id: id(note.id),
    title: string(note.title),
    text: string(note.text),
    color: color(note.color),
    created: number(note.created),
    updated: number(note.updated),
    version: parseVersion(note.version) ?? fail(),
    freshness: one(note.freshness, FRESHNESS),
  };
});

export const parseLockedSaved = parser((value): LockedSaved => {
  const saved = fields(value);
  return saved.is === "saved-as-copy"
    ? { is: "saved-as-copy", id: id(saved.id) }
    : { is: one(saved.is, ["saved"] as const) };
});

export const parseLockedTrash = parser((value): LockedTrashRow[] =>
  list(value, (item) => {
    const row = fields(item);
    return {
      id: id(row.id),
      title: string(row.title),
      deletedAt: number(row.deletedAt),
      color: color(row.color),
      moved: boolean(row.moved),
    };
  }),
);

export const parseLockedVersions = parser((value): LockedVersions => {
  const versions = fields(value);
  return {
    enabled: boolean(versions.enabled),
    versions: parseVersionRows(versions.versions) ?? fail(),
  };
});

export const parseLockedVersionText = parser((value): string => string(fields(value).text));

export const parseMoveAnswer = parser((value): MoveAnswer => {
  const answer = fields(value);
  return {
    moved: orNull(answer.moved, readMove),
    error: orNull(answer.error, string),
    moves: readMoves(answer.moves),
  };
});

export const parseMoves = parser(readMoves);

export const parseStickyStatus = parser((value): LockedStickyStatus => {
  const status = fields(value);
  return {
    phase: one(status.phase, PHASES),
    session: orNull(status.session, number),
    otherVault: boolean(status.otherVault),
    charactersMissing: boolean(status.charactersMissing),
  };
});

export const parseRemains = parser((value): Remains => {
  const remains = fields(value);
  return {
    versions: number(remains.versions),
    trash: number(remains.trash),
    temps: number(remains.temps),
  };
});

export const parseIds = parser((value): string[] => list(value, id));
export const parseId = parser(id);
export const parseCount = parser(number);
export const parsePlainKeys = parser((value): PlainKey[] => list(value, readKey));
