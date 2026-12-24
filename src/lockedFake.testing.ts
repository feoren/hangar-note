// A backend of locked notes for the tests: every command answers what the test set, and counts.

import { vi } from "vitest";

import type {
  LockedList,
  LockedNews,
  LockedNote,
  LockedRow,
  LockedSaved,
  LockedStatus,
  SetUp,
  VaultRow,
} from "./lockedNotes";

export const HOME = "home-vault";
export const FORMER = "former-vault";
export const NOTE_ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
export const COPY_ID = "2c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
/** Made up, and looked for in the page after every cover. */
export const TITLE = "Lantern plan";
export const TEXT = "Lantern plan\nsecret words";
export const CODE = "AAAA-BBBB-CCCC-DDDD-EEEE-FFFF-GGGG-HHHH";

export const news = (patch: Partial<LockedNews> = {}): LockedNews => ({
  charactersMissing: false,
  textsLost: 0,
  waitingForDisk: false,
  recovered: 0,
  vaultFileChanged: false,
  rescuedWaiting: false,
  moves: { open: [], ended: [], damaged: 0, stranded: [], reappeared: [], error: null },
  ...patch,
});

export const vault = (patch: Partial<VaultRow> = {}): VaultRow => ({
  vault: HOME,
  state: "usable",
  trust: "home",
  notes: 1,
  device: true,
  ...patch,
});

export const closed = (patch: Partial<LockedStatus> = {}): LockedStatus => ({
  phase: "locked",
  session: null,
  open: null,
  home: { is: "ready", vault: HOME },
  vaults: [vault()],
  notes: 1,
  minutes: 5,
  watched: true,
  settingUp: false,
  news: news(),
  ...patch,
});

export const opened = (patch: Partial<LockedStatus> = {}): LockedStatus =>
  closed({ phase: "unlocked", session: 7, open: HOME, ...patch });

export const none = (): LockedStatus => closed({ home: { is: "none" }, vaults: [], notes: 0 });

export const row = (patch: Partial<LockedRow> = {}): LockedRow => ({
  id: NOTE_ID,
  title: TITLE,
  created: 1,
  updated: 2,
  color: "mint",
  freshness: "current",
  onDesktop: false,
  ...patch,
});

export const note = (patch: Partial<LockedNote> = {}): LockedNote => ({
  session: 7,
  opening: 1,
  id: NOTE_ID,
  title: TITLE,
  text: TEXT,
  color: "mint",
  created: 1,
  updated: 2,
  version: "a".repeat(64),
  freshness: "current",
  ...patch,
});

/** An answer the test gives when it wants to. */
export function later<T>() {
  let resolve: (value: T) => void = () => undefined;
  let reject: (error: unknown) => void = () => undefined;
  const promise = new Promise<T>((yes, no) => {
    resolve = yes;
    reject = no;
  });
  return { promise, resolve, reject };
}

const tells = () => vi.fn(() => Promise.resolve(null));

type Handover = (session: number, opening: number | null, text: string | null) => Promise<null>;

export function fakeBackend() {
  /** What `lockedStatus` answers from now on. */
  const now = { status: opened() };
  const unlocked = { session: 7, vault: HOME, trouble: null, news: news() };
  return {
    now,
    lockedStatus: vi.fn(() => Promise.resolve(now.status)),
    lockedSetNames: tells(),
    lockedNewsRead: tells(),
    lockedEnter: tells(),
    lockedLeave: vi.fn<(session: number | null) => Promise<null>>(() => Promise.resolve(null)),
    lockedLock: tells(),
    lockedInput: tells(),
    lockedDrawn: tells(),
    lockedHandedOver: vi.fn<Handover>(() => Promise.resolve(null)),
    lockedUnlockCode: vi.fn<(vault: string | null, code: string) => Promise<typeof unlocked>>(() =>
      Promise.resolve(unlocked),
    ),
    lockedUnlockDevice: vi.fn(() => Promise.resolve(unlocked)),
    lockedCancelPrompt: tells(),
    lockedAllowWriting: tells(),
    lockedReinstate: tells(),
    lockedBeginSetUp: vi.fn<(startOver: boolean) => Promise<SetUp>>(() =>
      Promise.resolve({ code: CODE, asked: [1, 4], vault: "new-vault" }),
    ),
    lockedCancelSetUp: tells(),
    lockedCopyCode: tells(),
    lockedSaveCode: vi.fn(() => Promise.resolve({ is: "cancelled" as const })),
    lockedFinishSetUp: vi.fn(() => Promise.resolve(unlocked)),
    lockedPrepareDevice: vi.fn(() => Promise.resolve<"confirmed" | "unconfirmed">("confirmed")),
    lockedAddDevice: vi.fn<(session: number, accept: boolean) => Promise<null>>(() =>
      Promise.resolve(null),
    ),
    lockedCancelDevice: tells(),
    lockedRemoveDevice: tells(),
    lockedList: vi.fn<() => Promise<LockedList>>(() =>
      Promise.resolve({ rows: [row()], damaged: 0, newer: 0, foreign: 0, misplaced: [] }),
    ),
    lockedSearch: vi.fn(() => Promise.resolve([NOTE_ID])),
    lockedOpen: vi.fn(() => Promise.resolve(note())),
    lockedCreate: vi.fn(() => Promise.resolve(COPY_ID)),
    lockedRename: tells(),
    lockedSetColor: tells(),
    lockedAccept: tells(),
    lockedDelete: tells(),
    lockedDiscardBlank: vi.fn<(session: number, id: string) => Promise<boolean>>(() =>
      Promise.resolve(true),
    ),
    lockedTrash: vi.fn(() => Promise.resolve([])),
    lockedRestore: vi.fn(() => Promise.resolve(NOTE_ID)),
    lockedPurge: tells(),
    lockedVersions: vi.fn(() => Promise.resolve({ enabled: true, versions: [] })),
    lockedReadVersion: vi.fn(() => Promise.resolve("earlier")),
    lockedRestoreVersion: vi.fn(() => Promise.resolve({ is: "saved" as const })),
    lockedDraft: vi.fn<(session: number, opening: number, text: string) => Promise<null>>(() =>
      Promise.resolve(null),
    ),
    lockedSave: vi.fn<(session: number, opening: number, text: string) => Promise<LockedSaved>>(
      () => Promise.resolve({ is: "saved" }),
    ),
    lockedClose: vi.fn<Handover>(() => Promise.resolve(null)),
    lockedCopy: tells(),
    lockedToDesktop: tells(),
    lockedLockNote: vi.fn(() => Promise.resolve({ moved: null, error: null, moves: news().moves })),
    lockedRemoveLock: vi.fn(() =>
      Promise.resolve({ moved: null, error: null, moves: news().moves }),
    ),
    lockedResumeMoves: vi.fn(() => Promise.resolve(news().moves)),
    lockedBringBack: vi.fn(() => Promise.resolve([])),
    lockedDiscardDamaged: vi.fn(() => Promise.resolve(0)),
    lockedDiscard: vi.fn(() => Promise.resolve({ versions: 0, trash: 0, temps: 0 })),
    lockedAcceptPlain: tells(),
  };
}
