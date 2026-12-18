// "Import notes" (ADR 0029): the states of the notes area's import dialog and the backend's answers,
// checked field by field. The backend opens the folder dialog, reads the folder and makes the
// notes (`import_preview`, `import_run`, `import_cancel`); this module only decides what the
// dialog shows. No path reaches the window: the chosen folder is named by a token and its last part.

import { storageErrorText } from "./api";
import type { MessageKey } from "./i18n";

/** Why a file or folder did not become a note (`SkipReason` in the core's import module). */
export const IMPORT_REASONS = [
  "too-large",
  "not-utf8",
  "empty",
  "link",
  "unreadable",
  "too-deep",
  "over-limit",
  "no-title",
  "scope-full",
  "not-saved",
  "not-downloaded",
  "reserved-name",
] as const;
export type ImportReason = (typeof IMPORT_REASONS)[number];

const REASON_TEXTS: Readonly<Record<ImportReason, MessageKey>> = {
  "too-large": "import.reason.tooLarge",
  "not-utf8": "import.reason.notUtf8",
  empty: "import.reason.empty",
  link: "import.reason.link",
  unreadable: "import.reason.unreadable",
  "too-deep": "import.reason.tooDeep",
  "over-limit": "import.reason.overLimit",
  "no-title": "import.reason.noTitle",
  "scope-full": "import.reason.scopeFull",
  "not-saved": "import.reason.notSaved",
  "not-downloaded": "import.reason.notDownloaded",
  "reserved-name": "import.reason.reservedName",
};

export function reasonText(reason: ImportReason): MessageKey {
  return REASON_TEXTS[reason];
}

/** A file left out, by its path below the chosen folder. */
export interface ImportProblem {
  path: string;
  reason: ImportReason;
}

/** What only an import from Sticky Notes counts (`StickyCounts` in the core). */
export interface StickyCounts {
  /** Notes Sticky Notes marks as deleted: not imported. */
  deleted: number;
  /** Notes to import that hold images there: the images are not imported. */
  withImages: number;
  /** Notes from which control characters were removed. */
  cleaned: number;
}

export interface ImportPreview {
  /** Names the chosen folder for the run; never shown. */
  token: string;
  folderName: string;
  notes: number;
  duplicates: number;
  otherFiles: number;
  /** A limit was reached, so only part of the folder was read. */
  cut: boolean;
  convertedLinks: number;
  /** Of `convertedLinks`, the ones that lost their display text or section. */
  trimmedLinks: number;
  keptLinks: number;
  embeds: number;
  /** Notes whose front matter with tags, aliases or a date was removed. */
  clearedFrontMatter: number;
  /** Set for an import from Sticky Notes (ADR 0031), `null` for a folder. */
  sticky: StickyCounts | null;
  /** The first ones by path; `problemCount` counts all of them. */
  problems: ImportProblem[];
  problemCount: number;
}

export interface ImportOutcome {
  created: number;
  total: number;
  duplicates: number;
  cancelled: boolean;
  problems: ImportProblem[];
  problemCount: number;
}

export interface ImportProgress {
  done: number;
  total: number;
}

/** The dialog: closed, reading the chosen folder, the preview, the run, its result, a failure. */
export type ImportState =
  | { kind: "idle" }
  | {
      kind: "previewing";
      /** "Cancel" was pressed: the reading stops at the next file. */
      stopping: boolean;
      /** Sticky Notes' database is read (ADR 0031), not a folder. */
      sticky?: true;
    }
  | { kind: "ready"; preview: ImportPreview }
  | {
      kind: "importing";
      preview: ImportPreview;
      progress: ImportProgress;
      /** "Cancel" was pressed: the run stops before its next batch. */
      stopping: boolean;
    }
  | { kind: "done"; outcome: ImportOutcome }
  | { kind: "failed"; error: MessageKey };

export const IMPORT_IDLE: ImportState = Object.freeze({ kind: "idle" });

export type ImportEvent =
  /** The folder dialog or the file dialog opens, `sticky` for an import from Sticky Notes. */
  | { kind: "pick"; sticky?: boolean }
  /** The preview, `null` when the folder dialog was cancelled. */
  | { kind: "previewed"; preview: ImportPreview | null }
  | { kind: "start" }
  | { kind: "progress"; progress: ImportProgress }
  | { kind: "stop" }
  | { kind: "finished"; outcome: ImportOutcome }
  | { kind: "failed"; error: MessageKey }
  | { kind: "close" };

/**
 * The next state. An event that does not fit the state changes nothing: a late answer after the
 * dialog was closed, progress after the result, a second "Import". A running import or reading
 * cannot be closed, only stopped, so its result is never lost and the backend is never left busy.
 */
export function importStep(state: ImportState, event: ImportEvent): ImportState {
  switch (event.kind) {
    case "pick":
      return state.kind === "idle" || state.kind === "done" || state.kind === "failed"
        ? {
            kind: "previewing",
            stopping: false,
            ...(event.sticky === true ? { sticky: true } : {}),
          }
        : state;
    case "previewed":
      if (state.kind !== "previewing") return state;
      return event.preview === null ? IMPORT_IDLE : { kind: "ready", preview: event.preview };
    case "start":
      if (state.kind !== "ready" || state.preview.notes === 0) return state;
      return {
        kind: "importing",
        preview: state.preview,
        progress: { done: 0, total: state.preview.notes },
        stopping: false,
      };
    case "progress":
      if (state.kind !== "importing") return state;
      // Events may overtake each other; the bar never goes back.
      if (event.progress.done <= state.progress.done) return state;
      return {
        ...state,
        progress: {
          done: Math.min(event.progress.done, event.progress.total),
          total: event.progress.total,
        },
      };
    case "stop":
      return state.kind === "importing" || state.kind === "previewing"
        ? { ...state, stopping: true }
        : state;
    case "finished":
      return state.kind === "importing" ? { kind: "done", outcome: event.outcome } : state;
    case "failed":
      return state.kind === "previewing" || state.kind === "importing"
        ? { kind: "failed", error: event.error }
        : state;
    case "close":
      return state.kind === "importing" || state.kind === "previewing" ? state : IMPORT_IDLE;
  }
}

/** The token of the import the dialog shows, `null` while there is none. */
export function importToken(state: ImportState): string | null {
  return state.kind === "ready" || state.kind === "importing" ? state.preview.token : null;
}

const ERROR_TEXTS: Readonly<Record<string, MessageKey>> = {
  "not-local": "import.error.notLocal",
  "not-a-folder": "import.error.notAFolder",
  "notes-folder": "import.error.notesFolder",
  busy: "import.error.busy",
  "read-only": "import.error.readOnly",
  "not-downloaded": "import.error.notDownloaded",
  "unknown-import": "import.error.expired",
  "sticky-not-found": "import.error.stickyNotFound",
  unsupported: "import.error.unsupported",
  "sticky-unreadable": "import.error.stickyUnreadable",
};

/** Whether the dialog offers to choose the Sticky Notes file itself after this failure. */
export function offersFileChoice(error: MessageKey): boolean {
  return error === "import.error.stickyNotFound";
}

/** The sentence for a failed preview or run: never the backend's text or a path. */
export function importErrorText(error: unknown): MessageKey {
  if (typeof error === "string" && Object.hasOwn(ERROR_TEXTS, error)) {
    const key = ERROR_TEXTS[error];
    if (key !== undefined) return key;
  }
  return storageErrorText(error) ?? "import.error.failed";
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function count(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function isReason(value: unknown): value is ImportReason {
  return IMPORT_REASONS.some((reason) => reason === value);
}

/** The problems the backend named; one with a reason this version does not know is left out. */
function problemsOf(value: unknown): ImportProblem[] | null {
  if (!Array.isArray(value)) return null;
  const problems: ImportProblem[] = [];
  for (const each of value) {
    if (isRecord(each) && typeof each.path === "string" && isReason(each.reason)) {
      problems.push({ path: each.path, reason: each.reason });
    }
  }
  return problems;
}

function stickyOf(value: unknown): StickyCounts | null | undefined {
  if (value === undefined || value === null) return null;
  if (!isRecord(value)) return undefined;
  const deleted = count(value.deleted);
  const withImages = count(value.withImages);
  const cleaned = count(value.cleaned);
  return deleted === null || withImages === null || cleaned === null
    ? undefined
    : { deleted, withImages, cleaned };
}

/** The answer of `import_preview`: `null` when the folder dialog was cancelled. */
export function parseImportPreview(value: unknown): ImportPreview | null {
  if (value === null) return null;
  if (!isRecord(value) || !isRecord(value.hints)) throw new Error("import_preview: no preview");
  const { token, folderName, cut, hints } = value;
  const notes = count(value.notes);
  const duplicates = count(value.duplicates);
  const otherFiles = count(value.otherFiles);
  const convertedLinks = count(hints.convertedLinks);
  const trimmedLinks = count(hints.trimmedLinks);
  const keptLinks = count(hints.keptLinks);
  const embeds = count(hints.embeds);
  const clearedFrontMatter = count(hints.clearedFrontMatter);
  const problems = problemsOf(value.problems);
  const problemCount = count(value.problemCount);
  const sticky = stickyOf(value.sticky);
  if (
    sticky === undefined ||
    typeof token !== "string" ||
    token === "" ||
    typeof folderName !== "string" ||
    typeof cut !== "boolean" ||
    notes === null ||
    duplicates === null ||
    otherFiles === null ||
    convertedLinks === null ||
    trimmedLinks === null ||
    keptLinks === null ||
    embeds === null ||
    clearedFrontMatter === null ||
    problems === null ||
    problemCount === null
  ) {
    throw new Error("import_preview: malformed preview");
  }
  return {
    token,
    folderName,
    notes,
    duplicates,
    otherFiles,
    cut,
    convertedLinks,
    trimmedLinks: Math.min(trimmedLinks, convertedLinks),
    keptLinks,
    embeds,
    clearedFrontMatter,
    sticky,
    problems,
    problemCount: Math.max(problemCount, problems.length),
  };
}

/** The answer of `import_run`. */
export function parseImportOutcome(value: unknown): ImportOutcome {
  if (!isRecord(value)) throw new Error("import_run: no outcome");
  const created = count(value.created);
  const total = count(value.total);
  const duplicates = count(value.duplicates);
  const problems = problemsOf(value.problems);
  const problemCount = count(value.problemCount);
  if (
    created === null ||
    total === null ||
    duplicates === null ||
    typeof value.cancelled !== "boolean" ||
    problems === null ||
    problemCount === null
  ) {
    throw new Error("import_run: malformed outcome");
  }
  return {
    created,
    total,
    duplicates,
    cancelled: value.cancelled,
    problems,
    problemCount: Math.max(problemCount, problems.length),
  };
}

/** An `import-progress` event, `null` when it is not one. */
export function parseImportProgress(value: unknown): ImportProgress | null {
  if (!isRecord(value)) return null;
  const done = count(value.done);
  const total = count(value.total);
  return done === null || total === null ? null : { done, total };
}

/** How many problems are not listed by name ("And 3 more."). */
export function unlistedProblems(listed: readonly ImportProblem[], problemCount: number): number {
  return Math.max(0, problemCount - listed.length);
}

/**
 * Whether the dialog says how to bring in a folder kept by cloud storage: files left out as links
 * or as not downloaded. OneDrive keeps even a downloaded file as a reparse point, which the import
 * never reads (ADR 0029); a copy outside the cloud folder is plain files.
 */
export function showsCloudHint(problems: readonly ImportProblem[]): boolean {
  return problems.some(
    (problem) => problem.reason === "link" || problem.reason === "not-downloaded",
  );
}
