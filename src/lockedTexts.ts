// Which sentence the locked notes show for a code, a state or a count of the backend (ADR 0053).
// Pure, so that every code and every state is tested to have one. No title and no text of a locked
// note ever reaches this module.

import { folderMissing } from "./lockedArea";
import type { MessageKey, Params, PluralKey } from "./i18n";
import type {
  LockedHome,
  LockedList,
  LockedStatus,
  Move,
  Moves,
  PlainKey,
  Remains,
} from "./lockedNotes";

export type Line = { key: MessageKey; params?: Params } | { plural: PluralKey; count: number };

const CODES: Readonly<Record<string, MessageKey | null>> = {
  late: "locked.errLate",
  locked: "locked.errLocked",
  busy: "locked.errBusy",
  "session-not-watched": "locked.errNotWatched",
  "wrong-code": "locked.errWrongCode",
  "code-typo": "locked.errCodeTypo",
  "groups-differ": "locked.errGroups",
  "waits-for-other-vault": "locked.errWaitsOther",
  "no-set-up": "locked.errNoSetUp",
  "other-key": "locked.errOtherKey",
  "access-changed": "locked.errAccessChanged",
  unconfirmed: "locked.errUnconfirmed",
  "no-device-slot": "locked.errNoHello",
  "device-slot-outdated": "locked.errNoHello",
  "device-not-set-up": "locked.errHelloNotSetUp",
  "device-key-gone": "locked.errHelloKeyGone",
  // The person said no: nothing went wrong.
  "device-cancelled": null,
  "device-failed": "locked.errHelloFailed",
  "device-not-verified": "locked.errHelloFailed",
  "device-hardware-unconfirmed": "locked.helloUnconfirmed",
  "data-folder-synced": "locked.errSynced",
  "no-vault": "locked.folderMissing",
  exists: "locked.errExists",
  damaged: "locked.errDamaged",
  unreadable: "locked.errDamaged",
  "newer-format": "locked.errNewer",
  "read-only": "locked.errReadOnly",
  changed: "locked.errChanged",
  "open-elsewhere": "locked.errOpenElsewhere",
  "not-saved-yet": "locked.errNotSaved",
  "not-saved": "locked.errNotSaved",
  "has-images": "locked.errHasImages",
  "versions-off": "locked.errVersionsOff",
  "invalid-title": "notes.invalidTitle",
  "no-view": null,
};

/**
 * The sentence for a code, `null` where there is nothing to say. In a `former` place, opened with
 * its own code for reading, "unconfirmed" is about writing.
 */
export function codeText(code: string, former = false): MessageKey | null {
  if (former && code === "unconfirmed") return "locked.errFormer";
  // An own entry only: "constructor" is no code.
  return Object.hasOwn(CODES, code) ? (CODES[code] ?? null) : "error.failed";
}
export const KNOWN_CODES: readonly string[] = Object.keys(CODES);

export type NoticeAction =
  | { is: "newsRead" }
  | { is: "resume" }
  | { is: "giveUp"; journal: string }
  | { is: "openTrash" }
  | { is: "discardRecords" }
  | { is: "bringBack"; scope: string }
  | { is: "lockAgain" | "leavePlain"; key: PlainKey }
  | { is: "reinstate" };

export interface LockedNotice {
  key: string;
  lines: Line[];
  /** Why, as a code of the backend. */
  reason?: string;
  actions: NoticeAction[];
  /** Only says that what was asked for is done: no warning, and no sign in the sidebar. */
  done?: true;
}

/** Whether one of them is more than a plain success. */
export const needsLook = (notices: readonly LockedNotice[]): boolean =>
  notices.some((notice) => notice.done !== true);

const DONE: readonly MessageKey[] = ["locked.moveLocked", "locked.moveUnlocked"];
const isDone = (line: Line): boolean => "key" in line && DONE.includes(line.key);

const counted = (plural: PluralKey, count: number): Line[] =>
  count > 0 ? [{ plural, count }] : [];

/** What a move that has ended tells: that it is done, and what stays readable. */
function endedLines(move: Move): Line[] {
  const { outcome } = move;
  switch (outcome.is) {
    case "done":
      return [
        { key: move.way === "lock" ? "locked.moveLocked" : "locked.moveUnlocked" },
        ...counted("locked.leftLinks", outcome.left.links),
        ...counted("locked.leftImages", outcome.left.images),
        ...counted("locked.leftTrash", outcome.left.unclearTrash),
        ...counted("locked.leftLists", outcome.left.setAside),
        ...counted("locked.leftVersions", outcome.left.versions),
      ];
    case "both-kept":
      return [{ key: "locked.moveBothKept" }];
    case "called-off":
      return [{ key: "locked.moveCalledOff" }];
    default:
      return [];
  }
}

function openNotice(move: Move, open: boolean, home: LockedHome): LockedNotice | null {
  const { outcome, journal, way } = move;
  const key = `move:${journal}`;
  const giveUp: NoticeAction = { is: "giveUp", journal };
  const resume: NoticeAction[] = open ? [{ is: "resume" }] : [];
  const former = home.is !== "ready" || home.vault !== move.vault;
  const stuck =
    outcome.is === "waiting" || (outcome.is === "stopped" && outcome.code === "unconfirmed");
  if (former && stuck) {
    // It goes on only with a code that may be lost: there is always a way out.
    return {
      key,
      lines: [
        { key: "locked.moveWaitingFormer" },
        { key: way === "lock" ? "locked.plainStays" : "locked.gaveUpFormer" },
      ],
      actions: [giveUp],
    };
  }
  switch (outcome.is) {
    case "not-finished":
      return { key, lines: [{ key: "locked.moveNotFinished" }], actions: [...resume, giveUp] };
    case "waiting":
      // While the notes are open it goes on by itself; closed, the page has its "Unlock" anyway.
      return { key, lines: [{ key: "locked.moveWaiting" }], actions: [] };
    case "stopped":
      return {
        key,
        lines: [{ key: "locked.moveStopped" }],
        reason: outcome.code,
        actions: [...resume, giveUp],
      };
    default:
      return null;
  }
}

function movesNotices(moves: Moves, open: boolean, home: LockedHome): LockedNotice[] {
  const notices = moves.open.flatMap((move) => openNotice(move, open, home) ?? []);
  for (const { scope, files } of moves.stranded) {
    notices.push({
      key: `stranded:${scope}`,
      lines: [{ plural: "locked.stranded", count: files }],
      actions: [{ is: "bringBack", scope }],
    });
  }
  for (const key of moves.reappeared) {
    notices.push({
      key: `reappeared:${key.scope}:${key.id}`,
      lines: [{ key: "locked.reappeared" }],
      actions: [...(open ? [{ is: "lockAgain" as const, key }] : []), { is: "leavePlain", key }],
    });
  }
  if (moves.damaged > 0) {
    notices.push({
      key: "records",
      lines: [{ plural: "locked.records", count: moves.damaged }],
      // A text without a record is brought back first: the records may still tell of it.
      actions: moves.stranded.length === 0 ? [{ is: "discardRecords" }] : [],
    });
  }
  if (moves.error !== null) {
    notices.push({
      key: "moves-error",
      lines: [{ key: "locked.movesUnread" }],
      reason: moves.error,
      actions: open ? [{ is: "resume" }] : [],
    });
  }
  return notices;
}

export interface NoticeInput {
  status: LockedStatus;
  /** The notes are open and listed on this page. */
  open: boolean;
  outcome: Move | null;
  remains: Remains | null;
}

/** Everything out of the ordinary, in one place: what went on first, then what needs somebody. */
export function lockedNotices({ status, open, outcome, remains }: NoticeInput): LockedNotice[] {
  const { news } = status;
  const ended = news.moves.ended.filter((move) => move.journal !== outcome?.journal);
  const told = [...(outcome === null ? [] : [outcome]), ...ended].map(endedLines);
  const lines: Line[] = [
    // One "Locked." says it, however many moves ended; what stays readable is always told.
    ...told.flat().filter((line, at, all) => {
      return "plural" in line || all.findIndex((o) => "key" in o && o.key === line.key) === at;
    }),
    ...(remains === null
      ? []
      : [
          {
            key: "locked.remains" as const,
            params: { versions: remains.versions, trash: remains.trash, temps: remains.temps },
          },
        ]),
    ...(news.charactersMissing ? [{ key: "locked.charactersMissing" as const }] : []),
    ...counted("locked.textsLost", news.textsLost),
    ...counted("locked.recovered", news.recovered),
  ];
  const trash = lines.some((line) => "plural" in line && line.plural === "locked.leftTrash");
  return [
    ...(news.waitingForDisk
      ? [{ key: "disk", lines: [{ key: "locked.waitingForDisk" as const }], actions: [] }]
      : []),
    ...(lines.length === 0
      ? []
      : [
          {
            key: "news",
            lines,
            ...(lines.every(isDone) ? { done: true as const } : {}),
            actions: [
              ...(trash ? [{ is: "openTrash" as const }] : []),
              { is: "newsRead" as const },
            ],
          },
        ]),
    ...(news.rescuedWaiting && open
      ? [{ key: "rescued", lines: [{ key: "locked.rescuedWaiting" as const }], actions: [] }]
      : []),
    ...(news.vaultFileChanged && open
      ? [
          {
            key: "access",
            lines: [{ key: "locked.accessFile" as const }],
            actions: [{ is: "reinstate" as const }],
          },
        ]
      : []),
    ...movesNotices(news.moves, open, status.home),
  ];
}

/** Files of the folder that are not in the list; quiet lines below it. */
export const listLines = (list: LockedList): Line[] => [
  ...counted("locked.damaged", list.damaged),
  ...counted("locked.newer", list.newer),
  ...counted("locked.misplaced", list.misplaced.length),
  ...counted("locked.foreign", list.foreign),
];

/** Why the notes cannot be opened now, when no place of them can. */
export function closedText(status: LockedStatus): MessageKey {
  const states = status.vaults.map((row) => row.state);
  // A place that is only named and not there may be on a drive that is away.
  if (folderMissing(status) || states.includes("missing")) return "locked.folderMissing";
  if (states.includes("newer-format")) return "locked.errNewer";
  if (states.includes("damaged")) return "locked.errDamaged";
  return (status.home.is === "trouble" ? codeText(status.home.code) : null) ?? "locked.errDamaged";
}
