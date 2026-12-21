// The selection of notes in the list (ADR 0033): which notes are chosen, the clicks and keys that
// choose them, and the actions on all of them at once. The rules are the pure functions of
// selection.ts; this hook wires them to the page and to the existing single-note commands, which
// run one after the other. Every action is one step for the person: one notice, one "Undo".
//
// What it needs from the notes area (the open note's save, the notices, the reload) comes in as
// `SelectionEnv`, so the notes area stays the one place that owns those.

import { useEffect, useRef, useState, type ReactNode } from "react";

import {
  deleteNote,
  isReadOnly,
  restoreNote,
  setNoteArchived,
  setNoteCategory,
  setNoteColor,
  setNotePinned,
  type Category,
} from "./api";
import { swatchVariables, type NoteColor, type Theme } from "./colors";
import { errorMessage } from "./errors";
import { pluralKey, type Language, type Translate } from "./i18n";
import { ArchiveIcon, PinIcon } from "./icons";
import { noteKey, sameNote, type NoteRef } from "./notes";
import type { Notice } from "./NoticeSlot";
import type { NoticeKind } from "./notices";
import type { MenuItem } from "./PopupMenu";
import {
  allOf,
  appliedTo,
  archiveAvailable,
  batchOutcome,
  bulkTargets,
  categoryTarget,
  doneKey,
  extended,
  nextFocusAfterRemoval,
  NO_SELECTION,
  only,
  partialKey,
  pinTarget,
  pruned,
  ranged,
  runBatch,
  toggled,
  uniformColor,
  type BatchResult,
  type BulkOp,
  type Selection,
} from "./selection";
import { currentPlatform, matchSelectionShortcut, selectionClick } from "./shortcuts";
import type { Row } from "./useNotesArea";

const PLATFORM = currentPlatform();

/** What the selection takes from the notes area. */
export interface SelectionEnv {
  t: Translate;
  language: Language;
  theme: Theme;
  /** Whether the notes can be written now; the actions are offered only then. */
  writable: boolean;
  writableRef: { readonly current: boolean };
  /** The rows the list shows, in order: the notes that can be selected. */
  rows: readonly Row[];
  /** Changes whenever the selection must end (`contextKey`). */
  context: string;
  categories: readonly Category[];
  inform: (notice: Notice) => void;
  report: (notice: Notice) => void;
  dismiss: (kind: NoticeKind, notice: Notice) => void;
  /** An error from the backend as a plain sentence; read only, which has its own line, as none. */
  fail: (error: unknown) => void;
  /**
   * Before notes go into the archive or the trash: a card's tick that is on its way lands, and the
   * open note, if it is among `refs`, is saved. `ok` is false when it could not be saved (nothing
   * must change then); `gone` lists notes that ended up empty and were dropped on leaving.
   */
  releaseOpen: (
    refs: readonly NoteRef[],
    mode: "archive" | "delete",
  ) => Promise<{ ok: boolean; gone: readonly NoteRef[] }>;
  /** Closes the open note once it is archived (saving what was typed meanwhile). */
  closeOpen: (refs: readonly NoteRef[]) => Promise<void>;
  /** The open note's color, kept in step with the list. */
  setOpenColor: (ref: NoteRef, color: NoteColor) => void;
  /**
   * While the actions run, the notes area ignores the change events they cause and loads the
   * list once at the end (`afterBulk`) instead of once per note.
   */
  holdReloads: () => void;
  afterBulk: () => Promise<void>;
  focusRow: (key: string | null) => void;
}

/** The eight colors as a group of the menu, `chosen` marked (`null`: the notes differ). */
type SwatchGroup = (chosen: NoteColor | null, pick: (color: NoteColor) => void) => ReactNode;

/** One step of an action for one row, and the step that takes it back. */
interface Step {
  apply: (row: Row) => Promise<unknown>;
  revert: (row: Row) => Promise<unknown>;
}

function stepOf(op: BulkOp): Step {
  switch (op.kind) {
    case "color":
      return {
        apply: (row) => setNoteColor(row.folder, row.id, op.color),
        revert: (row) => setNoteColor(row.folder, row.id, row.color),
      };
    case "pin":
      return {
        apply: (row) => setNotePinned(row.folder, row.id, op.pinned),
        revert: (row) => setNotePinned(row.folder, row.id, !op.pinned),
      };
    case "category":
      return {
        apply: (row) => setNoteCategory(row.folder, row.id, op.id, op.member),
        revert: (row) => setNoteCategory(row.folder, row.id, op.id, !op.member),
      };
    case "archive":
      return {
        apply: (row) => setNoteArchived(row.folder, row.id, true),
        revert: (row) => setNoteArchived(row.folder, row.id, false),
      };
    case "delete":
      return {
        apply: (row) => deleteNote(row.folder, row.id),
        revert: (row) => restoreNote(row.folder, row.id),
      };
  }
}

export function useSelection(env: SelectionEnv) {
  const { t } = env;
  const [selection, setSelection] = useState<Selection>(NO_SELECTION);
  const [seenContext, setSeenContext] = useState(env.context);
  const envRef = useRef(env);
  useEffect(() => {
    envRef.current = env;
  });
  /**
   * The actions and their "Undo" run one after another, in the order they were asked for: one
   * asked for while another runs waits for it, never runs beside it and is never dropped.
   */
  const queue = useRef<Promise<void>>(Promise.resolve());
  /** Jobs asked for and not yet finished. */
  const pending = useRef(0);
  /**
   * What the jobs of the queue left each note as, by key (`null`: deleted). The list shows a change
   * only after it rendered again, later than the next job of the queue starts, so while jobs follow
   * each other they read their notes here first. Emptied once the queue runs dry.
   */
  const settled = useRef(new Map<string, Row | null>());
  const enqueue = (job: () => Promise<void>): Promise<void> => {
    pending.current += 1;
    const next = queue.current.then(job).finally(() => {
      pending.current -= 1;
      if (pending.current === 0) settled.current.clear();
    });
    // A failed job must not stop the ones behind it; it has told the person itself.
    queue.current = next.catch(() => undefined);
    return next;
  };
  /**
   * The rows as the list holds them when a queued action starts: an action that waited sees what
   * the one before it changed, so its targets and its "Undo" start from there; a note the one
   * before took out of the list (archived, deleted) is left alone.
   */
  const fresh = (rows: readonly Row[]): Row[] =>
    rows.flatMap((row) => {
      const key = noteKey(row);
      if (settled.current.has(key)) {
        const known = settled.current.get(key);
        return known == null ? [] : [known];
      }
      return envRef.current.rows.filter((shown) => sameNote(shown, row));
    });

  const order = env.rows.map(noteKey);
  // A change of place ends the selection; after a reload only notes still shown stay chosen.
  let current = selection;
  if (seenContext !== env.context) {
    setSeenContext(env.context);
    setSelection(NO_SELECTION);
    current = NO_SELECTION;
  }
  const kept = pruned(current, order);
  if (kept !== current) setSelection(kept);
  current = kept;

  const rows = env.rows.filter((row) => current.keys.has(noteKey(row)));
  const count = rows.length;
  const isSelected = (row: Row) => current.keys.has(noteKey(row));
  /** The row is one of two or more selected notes, so an action on it acts on all of them. */
  const covers = (row: Row) => env.writable && count >= 2 && isSelected(row);

  const clear = () => {
    setSelection(NO_SELECTION);
  };

  // ---- Clicks and keys -------------------------------------------------------------------------

  /** `true` when the click chose notes instead of opening one. */
  const onClick = (row: Row, event: React.MouseEvent<HTMLElement>): boolean => {
    const kind = selectionClick(event, PLATFORM);
    if (kind === null) {
      // A plain click opens the note and ends the selection.
      if (current.keys.size > 0) clear();
      return false;
    }
    event.preventDefault();
    const key = noteKey(row);
    const keys = envRef.current.rows.map(noteKey);
    setSelection((before) =>
      kind === "toggle" ? toggled(before, key) : ranged(before, keys, key, kind === "rangeAdd"),
    );
    return true;
  };

  /**
   * The selection's keys on a row (`columns`: the paper look's grid). `true` when the key was
   * the selection's and nothing else should handle it.
   */
  const onKey = (
    row: Row,
    index: number,
    event: React.KeyboardEvent<HTMLElement>,
    columns?: number,
  ): boolean => {
    const action = matchSelectionShortcut(event, PLATFORM);
    if (action === null) return false;
    const key = noteKey(row);
    if (action === "clear") {
      if (current.keys.size === 0) return false;
      event.preventDefault();
      clear();
      return true;
    }
    event.preventDefault();
    if (action === "toggle") {
      setSelection((before) => toggled(before, key));
      return true;
    }
    if (action === "all") {
      setSelection(allOf(order));
      return true;
    }
    const across = Math.max(1, columns ?? 1);
    const step =
      action === "extendRight"
        ? 1
        : action === "extendLeft"
          ? -1
          : action === "extendDown"
            ? across
            : -across;
    let at = index + step;
    // Down from a full grid row onto a shorter last one: its last card is the nearest.
    if (
      at >= order.length &&
      step > 1 &&
      Math.floor(index / step) < Math.floor((order.length - 1) / step)
    ) {
      at = order.length - 1;
    }
    const target = order[at];
    if (target === undefined) return true;
    setSelection((before) => extended(before, order, key, target));
    envRef.current.focusRow(target);
    return true;
  };

  /**
   * Space is a button's click on the key's release; Ctrl+Space toggles on the press, so its
   * release must not also open the note.
   */
  const onKeyUp = (event: React.KeyboardEvent<HTMLElement>) => {
    if (matchSelectionShortcut(event, PLATFORM) === "toggle") event.preventDefault();
  };

  // ---- Actions ---------------------------------------------------------------------------------

  const reasonOf = (error: unknown): string | undefined => {
    const message = errorMessage(error, "action");
    return message === null ? undefined : envRef.current.t(message.key);
  };

  /** Runs `step` over `items` with the reloads held back, then loads once. */
  const runHeld = async <T,>(
    items: readonly T[],
    step: (item: T) => Promise<unknown>,
  ): Promise<BatchResult<T>> => {
    envRef.current.holdReloads();
    try {
      return await runBatch(items, step, isReadOnly);
    } finally {
      await envRef.current.afterBulk();
    }
  };

  const categoryName = (op: BulkOp): string =>
    op.kind === "category"
      ? (envRef.current.categories.find((each) => each.id === op.id)?.name ?? "")
      : "";

  /** The sentence for an action that went through for `done` notes. */
  const doneText = (op: BulkOp | "undo", done: number, name: string): string =>
    envRef.current.t(pluralKey(envRef.current.language, doneKey(op), done), {
      count: done,
      name,
    });

  /** Tells how an action ended: one notice with the one "Undo", or the honest count. */
  const conclude = (
    op: BulkOp | "undo",
    result: BatchResult<Row>,
    name: string,
    undo: (() => void) | null,
  ): void => {
    const e = envRef.current;
    const outcome = batchOutcome(result);
    const first = result.failed[0];
    if (outcome === "all" || first === undefined) {
      const notice: Notice = {
        message: doneText(op, result.done.length, name),
        ...(undo === null
          ? {}
          : {
              action: {
                label: e.t("notes.undo"),
                run: () => {
                  e.dismiss("info", notice);
                  undo();
                },
              },
            }),
      };
      e.inform(notice);
      return;
    }
    if (outcome === "none") {
      e.fail(first.error);
      return;
    }
    const total = result.done.length + result.failed.length;
    const detail = reasonOf(first.error);
    const notice: Notice = {
      message: e.t(partialKey(op), { done: result.done.length, total, name }),
      detail,
      ...(undo === null
        ? {}
        : {
            action: {
              label: e.t("notes.undo"),
              run: () => {
                e.dismiss("error", notice);
                undo();
              },
            },
          }),
    };
    // Read only has no sentence of its own here: the notes area learns of it and shows its chip.
    if (isReadOnly(first.error)) e.fail(first.error);
    e.report(notice);
  };

  /** Takes back what an action did (`done`: the rows as they were before it). */
  const takeBack = (op: BulkOp, done: readonly Row[], name: string): Promise<void> =>
    enqueue(async () => {
      if (!envRef.current.writableRef.current) {
        envRef.current.inform({ message: envRef.current.t("selection.readOnly") });
        return;
      }
      const step = stepOf(op);
      const result = await runHeld(done, step.revert);
      // Taken back: each note is as it was before the action.
      for (const row of result.done) settled.current.set(noteKey(row), row);
      if (op.kind === "color") {
        for (const row of result.done) envRef.current.setOpenColor(row, row.color);
      }
      conclude("undo", { done: result.done, failed: result.failed }, name, null);
    });

  const perform = (op: BulkOp, from: readonly Row[]): Promise<void> =>
    enqueue(async () => {
      const e = envRef.current;
      if (!e.writableRef.current) {
        e.inform({ message: e.t("selection.readOnly") });
        return;
      }
      const targets = bulkTargets(op, fresh(from));
      if (targets.length === 0) return;
      const before = e.rows.map(noteKey);
      let list = targets;
      if (op.kind === "archive" || op.kind === "delete") {
        const released = await e.releaseOpen(targets, op.kind);
        if (!released.ok) return;
        list = targets.filter((row) => !released.gone.some((gone) => sameNote(gone, row)));
        if (list.length === 0) {
          await e.afterBulk();
          return;
        }
      }
      const step = stepOf(op);
      const result = await runHeld(list, step.apply);
      for (const row of result.done) settled.current.set(noteKey(row), appliedTo(op, row));
      if (op.kind === "color") {
        for (const row of result.done) e.setOpenColor(row, op.color);
      }
      if (op.kind === "archive") await e.closeOpen(result.done);
      const name = categoryName(op);
      conclude(op, result, name, () => void takeBack(op, result.done, name));
      if (result.failed.length > 0 && result.done.length > 0) {
        setSelection(only(result.failed.map((each) => noteKey(each.item))));
      }
      if (op.kind === "archive" || op.kind === "delete") {
        const gone = new Set(result.done.map(noteKey));
        const next = nextFocusAfterRemoval(before, gone);
        requestAnimationFrame(() => {
          e.focusRow(next);
        });
      }
    });

  const color = (picked: NoteColor) => {
    void perform({ kind: "color", color: picked }, rows);
  };
  const pin = () => {
    void perform({ kind: "pin", pinned: pinTarget(rows) }, rows);
  };
  const toggleCategory = (id: string) => {
    void perform({ kind: "category", id, member: categoryTarget(rows, id) }, rows);
  };
  const archive = () => {
    void perform({ kind: "archive" }, rows);
  };
  const remove = () => {
    void perform({ kind: "delete" }, rows);
  };

  /**
   * A selected row dropped on a category files every selected note there. `true` when the drop
   * was the selection's; a row outside the selection is filed alone by the caller.
   */
  const drop = (row: Row, id: string): boolean => {
    if (!covers(row)) return false;
    const op: BulkOp = { kind: "category", id, member: true };
    if (bulkTargets(op, rows).length === 0) {
      // Nothing to file: say so instead of counting notes that were in it already.
      env.inform({ message: t("selection.alreadyIn", { name: categoryName(op) }) });
      return true;
    }
    void perform(op, rows);
    return true;
  };

  // ---- Menus -----------------------------------------------------------------------------------

  const categoryItems = (): MenuItem[] =>
    env.categories.length === 0
      ? []
      : [
          {
            type: "custom",
            key: "bulk-categories-heading",
            content: (
              <p className="menu-heading" aria-hidden="true">
                {t("categories.heading")}
              </p>
            ),
          },
          ...env.categories.map((category): MenuItem => {
            const all = rows.every((row) => row.categories.includes(category.id));
            return {
              type: "action",
              key: `bulk-category:${category.id}`,
              label: category.name,
              ariaLabel: t("categories.of", { names: category.name }),
              checked: all,
              keepOpen: true,
              leading: (
                <span
                  className="menu-dot"
                  style={swatchVariables(category.color, env.theme)}
                  aria-hidden="true"
                />
              ),
              run: () => {
                toggleCategory(category.id);
              },
            };
          }),
          { type: "separator", key: "bulk-sep-categories" },
        ];

  const colorItems = (swatch: SwatchGroup): MenuItem[] => [
    { type: "custom", key: "bulk-colors", content: swatch(uniformColor(rows), color) },
  ];

  /** The row menu of a selected row: the actions on every selected note. */
  const menu = (swatch: SwatchGroup): MenuItem[] => [
    ...colorItems(swatch),
    { type: "separator", key: "bulk-sep-colors" },
    ...categoryItems(),
    {
      type: "action",
      key: "bulk-pin",
      label: t(pinTarget(rows) ? "pin.pin" : "pin.unpin"),
      icon: <PinIcon size={14} />,
      run: pin,
    },
    ...(archiveAvailable(rows)
      ? [
          {
            type: "action" as const,
            key: "bulk-archive",
            label: t("archive.move"),
            icon: <ArchiveIcon size={14} />,
            run: archive,
          },
        ]
      : []),
    { type: "separator", key: "bulk-sep-delete" },
    {
      type: "action",
      key: "bulk-delete",
      label: t("selection.delete"),
      shortcut: t("key.delete"),
      danger: true,
      run: remove,
    },
  ];

  return {
    count,
    /** The selected rows, in the list's order. */
    rows,
    /** The bar shows from two notes on (ADR 0033). */
    barShown: count >= 2,
    /** What a screen reader hears whenever the count changes; nothing for none. */
    announce: count === 0 ? "" : t(pluralKey(env.language, "selection.count", count), { count }),
    isSelected,
    covers,
    clear,
    onClick,
    onKey,
    onKeyUp,
    drop,
    color,
    pin,
    toggleCategory,
    archive,
    remove,
    pinned: !pinTarget(rows),
    canArchive: archiveAvailable(rows),
    uniformColor: uniformColor(rows),
    categoryItems,
    colorItems,
    menu,
  };
}

export type SelectionModel = ReturnType<typeof useSelection>;
