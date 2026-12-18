import { describe, expect, it } from "vitest";

import {
  IMPORT_IDLE,
  importErrorText,
  importStep,
  offersFileChoice,
  importToken,
  parseImportOutcome,
  parseImportPreview,
  parseImportProgress,
  reasonText,
  showsCloudHint,
  unlistedProblems,
  type ImportPreview,
  type ImportState,
} from "./importFlow";

const preview: ImportPreview = {
  token: "a1b2",
  folderName: "vault",
  notes: 3,
  duplicates: 1,
  otherFiles: 2,
  cut: false,
  convertedLinks: 4,
  trimmedLinks: 3,
  keptLinks: 1,
  embeds: 2,
  clearedFrontMatter: 2,
  sticky: null,
  problems: [{ path: "big.md", reason: "too-large" }],
  problemCount: 1,
};

const outcome = {
  created: 3,
  total: 3,
  duplicates: 1,
  cancelled: false,
  problems: [],
  problemCount: 0,
};

describe("importStep (ADR 0029)", () => {
  const ready: ImportState = { kind: "ready", preview };

  it("walks from the folder to the preview, the run and its result", () => {
    let state = importStep(IMPORT_IDLE, { kind: "pick" });
    expect(state).toEqual({ kind: "previewing", stopping: false });
    state = importStep(state, { kind: "previewed", preview });
    expect(state).toEqual(ready);
    state = importStep(state, { kind: "start" });
    expect(state).toEqual({
      kind: "importing",
      preview,
      progress: { done: 0, total: 3 },
      stopping: false,
    });
    state = importStep(state, { kind: "progress", progress: { done: 2, total: 3 } });
    expect(state.kind === "importing" && state.progress.done).toBe(2);
    state = importStep(state, { kind: "finished", outcome });
    expect(state).toEqual({ kind: "done", outcome });
    expect(importStep(state, { kind: "close" })).toEqual(IMPORT_IDLE);
  });

  it("closes again when the folder dialog was cancelled", () => {
    const state = importStep(
      { kind: "previewing", stopping: false },
      { kind: "previewed", preview: null },
    );
    expect(state).toEqual(IMPORT_IDLE);
  });

  it("starts nothing when there is nothing new to import", () => {
    const empty: ImportState = { kind: "ready", preview: { ...preview, notes: 0 } };
    expect(importStep(empty, { kind: "start" })).toBe(empty);
  });

  it("keeps a running import open until its result, and stops it on request", () => {
    const running = importStep(ready, { kind: "start" });
    expect(importStep(running, { kind: "close" })).toBe(running);
    const stopping = importStep(running, { kind: "stop" });
    expect(stopping.kind === "importing" && stopping.stopping).toBe(true);
    const done = importStep(stopping, {
      kind: "finished",
      outcome: { ...outcome, cancelled: true },
    });
    expect(done.kind).toBe("done");
  });

  it("never lets the progress go back or beyond its total", () => {
    let state = importStep(ready, { kind: "start" });
    state = importStep(state, { kind: "progress", progress: { done: 2, total: 3 } });
    expect(importStep(state, { kind: "progress", progress: { done: 1, total: 3 } })).toBe(state);
    const over = importStep(state, { kind: "progress", progress: { done: 9, total: 3 } });
    expect(over.kind === "importing" && over.progress).toEqual({ done: 3, total: 3 });
  });

  it("ignores answers that arrive after the dialog was closed", () => {
    expect(importStep(IMPORT_IDLE, { kind: "previewed", preview })).toBe(IMPORT_IDLE);
    expect(importStep(IMPORT_IDLE, { kind: "finished", outcome })).toBe(IMPORT_IDLE);
    expect(importStep(ready, { kind: "failed", error: "import.error.failed" })).toBe(ready);
  });

  it("shows a failure and lets the person choose again", () => {
    const failed = importStep(
      { kind: "previewing", stopping: false },
      { kind: "failed", error: "import.error.notLocal" },
    );
    expect(failed).toEqual({ kind: "failed", error: "import.error.notLocal" });
    expect(importStep(failed, { kind: "pick" })).toEqual({ kind: "previewing", stopping: false });
    expect(importStep(failed, { kind: "pick", sticky: true })).toEqual({
      kind: "previewing",
      stopping: false,
      sticky: true,
    });
  });

  it("lets a reading be stopped but not closed, and closes once it answers", () => {
    const reading = importStep(IMPORT_IDLE, { kind: "pick" });
    expect(importStep(reading, { kind: "close" })).toBe(reading);
    const stopping = importStep(reading, { kind: "stop" });
    expect(stopping).toEqual({ kind: "previewing", stopping: true });
    expect(importStep(stopping, { kind: "previewed", preview: null })).toEqual(IMPORT_IDLE);
  });

  it("names the token only while there is an import to run or stop", () => {
    expect(importToken(ready)).toBe("a1b2");
    expect(importToken(importStep(ready, { kind: "start" }))).toBe("a1b2");
    expect(importToken(IMPORT_IDLE)).toBeNull();
    expect(importToken({ kind: "done", outcome })).toBeNull();
  });
});

describe("the backend's answers", () => {
  const sent = {
    token: "a1b2",
    folderName: "vault",
    notes: 3,
    duplicates: 1,
    otherFiles: 2,
    cut: false,
    hints: { convertedLinks: 4, trimmedLinks: 3, keptLinks: 1, embeds: 2, clearedFrontMatter: 2 },
    problems: [
      { path: "big.md", reason: "too-large" },
      { path: "new.md", reason: "from-a-later-version" },
    ],
    problemCount: 2,
  };

  it("reads the losses a preview counts and never more trimmed links than converted ones", () => {
    const read = parseImportPreview({
      ...sent,
      hints: { ...sent.hints, trimmedLinks: 9 },
    });
    expect(read?.trimmedLinks).toBe(4);
    expect(read?.clearedFrontMatter).toBe(2);
    expect(() =>
      parseImportPreview({ ...sent, hints: { ...sent.hints, clearedFrontMatter: undefined } }),
    ).toThrow();
    expect(() =>
      parseImportPreview({ ...sent, hints: { ...sent.hints, trimmedLinks: "3" } }),
    ).toThrow();
  });

  it("reads a preview field by field", () => {
    expect(parseImportPreview(sent)).toEqual({ ...preview, problemCount: 2 });
    expect(parseImportPreview(null)).toBeNull();
  });

  it("reads what only a Sticky Notes preview counts, and refuses a malformed count", () => {
    const sticky = { deleted: 2, withImages: 1, cleaned: 0 };
    expect(parseImportPreview({ ...sent, sticky })?.sticky).toEqual(sticky);
    expect(parseImportPreview(sent)?.sticky).toBeNull();
    expect(() => parseImportPreview({ ...sent, sticky: { ...sticky, deleted: -1 } })).toThrow();
    expect(() => parseImportPreview({ ...sent, sticky: { deleted: 1 } })).toThrow();
    expect(() => parseImportPreview({ ...sent, sticky: "yes" })).toThrow();
  });

  it("refuses a preview with a field missing or malformed", () => {
    expect(() => parseImportPreview({ ...sent, token: "" })).toThrow();
    expect(() => parseImportPreview({ ...sent, notes: -1 })).toThrow();
    expect(() => parseImportPreview({ ...sent, hints: null })).toThrow();
    expect(() => parseImportPreview("vault")).toThrow();
  });

  it("reads an outcome and counts at least the problems it names", () => {
    expect(
      parseImportOutcome({ ...outcome, problems: [{ path: "a.md", reason: "empty" }] }),
    ).toEqual({ ...outcome, problems: [{ path: "a.md", reason: "empty" }], problemCount: 1 });
    expect(() => parseImportOutcome({ ...outcome, cancelled: "no" })).toThrow();
  });

  it("reads progress, nothing else", () => {
    expect(parseImportProgress({ done: 1, total: 4 })).toEqual({ done: 1, total: 4 });
    expect(parseImportProgress({ done: 1.5, total: 4 })).toBeNull();
    expect(parseImportProgress("1/4")).toBeNull();
  });
});

describe("texts", () => {
  it("says every failure in its own words, never the backend's", () => {
    expect(importErrorText("not-local")).toBe("import.error.notLocal");
    expect(importErrorText("notes-folder")).toBe("import.error.notesFolder");
    expect(importErrorText("busy")).toBe("import.error.busy");
    expect(importErrorText("not-downloaded")).toBe("import.error.notDownloaded");
    expect(importErrorText("unknown-import")).toBe("import.error.expired");
    expect(importErrorText("sticky-not-found")).toBe("import.error.stickyNotFound");
    expect(importErrorText("unsupported")).toBe("import.error.unsupported");
    expect(importErrorText("sticky-unreadable")).toBe("import.error.stickyUnreadable");
    expect(importErrorText("disk-full")).toBe("storage.diskFull");
    expect(importErrorText("C:\\somewhere")).toBe("import.error.failed");
    expect(importErrorText(new Error("x"))).toBe("import.error.failed");
  });

  it("offers to choose the Sticky Notes file only when its usual place is empty", () => {
    expect(offersFileChoice("import.error.stickyNotFound")).toBe(true);
    expect(offersFileChoice("import.error.unsupported")).toBe(false);
    expect(offersFileChoice("import.error.failed")).toBe(false);
  });

  it("has a sentence for every reason and counts the problems not listed", () => {
    expect(reasonText("not-utf8")).toBe("import.reason.notUtf8");
    expect(reasonText("not-downloaded")).toBe("import.reason.notDownloaded");
    expect(reasonText("reserved-name")).toBe("import.reason.reservedName");
    expect(unlistedProblems(preview.problems, 5)).toBe(4);
    expect(unlistedProblems(preview.problems, 1)).toBe(0);
  });

  it("tells how to bring in a cloud folder only when links or cloud files were left out", () => {
    expect(showsCloudHint([{ path: "a.md", reason: "link" }])).toBe(true);
    expect(showsCloudHint([{ path: "b", reason: "not-downloaded" }])).toBe(true);
    expect(showsCloudHint([{ path: "c.md", reason: "too-large" }])).toBe(false);
    expect(showsCloudHint([])).toBe(false);
  });
});
