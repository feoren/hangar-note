// The notes side by side (ADR 0071): the four panes, which of them show and where, and the steps
// that change it. A step first saves every note that has to go; one that cannot be saved keeps the
// arrangement as it is, with its pane in focus and the warning. Which pane a note goes to is
// decided in arrangement.ts, how a note is kept safe in useNotePane.tsx.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { listNoteFolders, readNote, type FolderInfo } from "./api";
import { closed, focusedOn, ONE_NOTE, zoneOf, type Arrangement, type Step } from "./arrangement";
import { sameNote, type NoteRef } from "./notes";
import { ratiosFor, withoutRatios, withRatios, type PaneRatios } from "./paneRatios";
import { NO_PANES, readPanes, writePanes, type StoredNote } from "./panesStore";
import { zoneCount, type LayoutId, type Ratios } from "./snapLayouts";
import { useNotePane, type NotePane, type PaneEnv } from "./useNotePane";

export function useNotePanes(
  lent: Omit<PaneEnv, "elsewhereRef" | "focusedRef" | "severalRef">,
  /** Whether the look shows notes side by side; `false` before it is known, and in paper. */
  offered: boolean,
) {
  const [arrangement, setArrangement] = useState<Arrangement>(ONE_NOTE);
  /** The arrangement as the last step left it, ahead of the render that shows it. */
  const now = useRef(arrangement);
  const [ratios, setRatios] = useState<PaneRatios>(NO_PANES.ratios);
  /** Only the focused pane is in sight: the window is too small, or the look shows one note. */
  const [alone, setAlone] = useState(false);
  const aloneRef = useRef(alone);
  useEffect(() => {
    aloneRef.current = alone;
  });

  const elsewhereRef = useRef<(ref: NoteRef, pane: number) => boolean>(() => false);
  const severalRef = useRef(false);
  const env: PaneEnv = { ...lent, elsewhereRef, focusedRef: now, severalRef };
  const first = useNotePane(0, env);
  const second = useNotePane(1, env);
  const third = useNotePane(2, env);
  const fourth = useNotePane(3, env);
  const panes: readonly NotePane[] = [first, second, third, fourth];
  const panesRef = useRef(panes);
  useEffect(() => {
    panesRef.current = panes;
  });
  /** The pane now: its parts are the same for good, only what it renders with is newer. */
  const paneAt = (index: number): NotePane => panes[index] ?? first;
  const paneNow = useCallback((index: number): NotePane => {
    const [zero, one, two, three] = panesRef.current;
    const pane = index === 1 ? one : index === 2 ? two : index === 3 ? three : zero;
    if (pane === undefined) throw new Error(`no pane ${String(index)}`);
    return pane;
  }, []);

  /** The pane `element` stands in, else the focused one. */
  const paneAround = useCallback(
    (element: Element): NotePane => {
      const named = Number(element.closest("[data-pane]")?.getAttribute("data-pane") ?? NaN);
      return paneNow(Number.isInteger(named) ? named : now.current.focus);
    },
    [paneNow],
  );

  const put = useCallback((next: Arrangement) => {
    if (next === now.current) return;
    now.current = next;
    setArrangement(next);
  }, []);

  /** The pane that shows `ref` or is about to, `null` for a note open nowhere here. */
  const paneWith = useCallback((ref: NoteRef): NotePane | null => {
    const all = panesRef.current;
    return (
      all.find((pane) => pane.holds(ref)) ??
      all.find((pane) => pane.opening.current !== null && sameNote(pane.opening.current, ref)) ??
      null
    );
  }, []);

  /** A pane that holds a note, also one on its way in. */
  const filled = useCallback(
    (index: number) => {
      const pane = paneNow(index);
      return pane.noteRef.current !== null || pane.opening.current !== null;
    },
    [paneNow],
  );
  /** The same without a draft nobody wrote in, which any note may replace. */
  const taken = useCallback(
    (index: number) => {
      const pane = paneNow(index);
      if (pane.opening.current !== null) return true;
      const open = pane.noteRef.current;
      return (
        open !== null && !(open.id === null && pane.textRef.current === pane.untouched.current)
      );
    },
    [paneNow],
  );

  useEffect(() => {
    elsewhereRef.current = (ref, index) =>
      panesRef.current.some((pane) => pane.index !== index && pane.holds(ref));
    severalRef.current = arrangement.slots.filter(filled).length > 1;
  });

  /** The focus onto a pane. One whose note changed outside says so again. */
  const focusPane = useCallback(
    (index: number) => {
      const next = focusedOn(now.current, index);
      if (next === now.current) return;
      put(next);
      paneNow(index).textStays();
    },
    [paneNow, put],
  );

  /**
   * Saves the notes of `list` before they go. `false`: one could not be saved, so nothing may
   * change; its pane has the focus. `byPerson`: the person asked, so it warns, and a second try
   * within 10 s leaves without the text that cannot be saved (leaveAnyway.ts), of all of them or
   * of none. The warning names one note, so a try counts as the first one only for that note:
   * several are named one after the other, and no text goes that was not warned about.
   */
  const leaveAll = useCallback(
    async (list: readonly NotePane[], byPerson: boolean): Promise<boolean> => {
      const asked = Date.now();
      const stuck: NotePane[] = [];
      // Again when one was typed into while another was saved.
      do {
        for (const pane of list) if (!(await pane.leave())) stuck.push(pane);
      } while (stuck.length === 0 && list.some((pane) => !pane.settled()));
      if (stuck.length === 0) {
        for (const pane of list) {
          pane.leaveAnyway.current.reset();
          if (byPerson) pane.clearWarning();
        }
        return true;
      }
      if (!byPerson) return false;
      const named: NotePane[] = [];
      for (const pane of stuck) {
        if (pane.leaveAnyway.current.refused(asked)) {
          named.push(pane);
          continue;
        }
        // Not named yet, or just now: it is this warning's turn. The ones named before wait for
        // the same next try.
        for (const before of named) before.leaveAnyway.current.refused();
        focusPane(pane.index);
        pane.warnUnsaved();
        return false;
      }
      for (const pane of stuck) pane.dropText();
      return true;
    },
    [focusPane],
  );

  /**
   * Another arrangement. `make` says it from the one now, asked again after every wait, so a note
   * opened or typed in meanwhile counts. `false`: a note could not be saved and all stays.
   */
  const arrange = useCallback(
    async (make: (now: Arrangement) => Step, byPerson = true): Promise<boolean> => {
      for (;;) {
        const before = now.current;
        const { next, closing } = make(before);
        const going = closing.map(paneNow);
        if (going.length > 0) {
          if (!(await leaveAll(going, byPerson))) return false;
          // Typed into one of them meanwhile, or another step came between: once more.
          if (now.current !== before || going.some((pane) => !pane.settled())) continue;
        }
        for (const pane of panesRef.current) {
          if (closing.includes(pane.index) || !next.slots.includes(pane.index)) empty(pane);
        }
        put(next);
        return true;
      }
    },
    [leaveAll, paneNow, put],
  );

  // ---- Across a restart ------------------------------------------------------------------------

  /** What was kept is back (or was nothing): from now on the arrangement is written. */
  const [restored, setRestored] = useState(false);
  useEffect(() => {
    if (!offered) return;
    let live = true;
    void restore().finally(() => {
      if (live) setRestored(true);
    });
    return () => {
      live = false;
      // Paper came: what was kept stays kept for the way back.
      void Promise.resolve().then(() => {
        setRestored(false);
      });
    };

    async function restore(): Promise<void> {
      const kept = readPanes();
      setRatios(kept.ratios);
      if (kept.layout === "single" || kept.notes.every((note) => note === null)) return;
      const folders = await listNoteFolders().catch((): FolderInfo[] => []);
      const before = now.current;
      if (!live || before.layout !== "single") return;
      const refs = kept.notes.map((note) => (note === null ? null : refOf(note, folders)));
      // A note open already (asked for on the command line) keeps its pane and the focus.
      const own = paneNow(before.focus);
      const open = own.opening.current ?? own.noteRef.current;
      const zone = refs.findIndex((ref) => ref !== null && own.holds(ref));
      const ownZone = zone >= 0 ? zone : kept.focus;
      const slots = [0, 1, 2, 3].filter((index) => index !== own.index).slice(0, refs.length - 1);
      slots.splice(ownZone, 0, own.index);
      put({ layout: kept.layout, slots, focus: own.index, large: false });
      await Promise.all(
        refs.map(async (ref, at) => {
          const pane = paneNow(slots[at] ?? 0);
          if (pane === own && open !== null) return;
          const wanted = kept.notes[at] !== null;
          const came = ref !== null && (await bring(pane, ref));
          // Deleted, locked or not readable any more: left out, and the others share its room.
          if (wanted && !came && !filled(pane.index))
            put(closed(now.current, pane.index, filled).next);
        }),
      );
    }

    /** Reads a note into an empty pane; without a word when it is gone. */
    async function bring(pane: NotePane, ref: NoteRef): Promise<boolean> {
      if (paneWith(ref) !== null) return false;
      const mine = pane.begin(ref);
      try {
        const fresh = await readNote(ref.folder, ref.id);
        if (mine !== pane.generation.current) return true;
        pane.showNote(fresh, false);
        return true;
      } catch {
        return false;
      } finally {
        pane.arrived(mine);
      }
    }
  }, [filled, offered, paneNow, paneWith, put]);

  const kept = arrangement.slots.map((index): StoredNote | null => {
    const note = paneAt(index).note;
    return note?.id == null || note.folderKey === null
      ? null
      : { folderKey: note.folderKey, id: note.id };
  });
  const stored = JSON.stringify({
    layout: arrangement.layout,
    focus: zoneOf(arrangement, arrangement.focus) ?? 0,
    notes: kept,
    ratios,
  });
  const latest = useRef({ layout: arrangement.layout, focus: 0, notes: kept, ratios });
  useEffect(() => {
    latest.current = {
      layout: arrangement.layout,
      focus: zoneOf(arrangement, arrangement.focus) ?? 0,
      notes: kept,
      ratios,
    };
  });
  useEffect(() => {
    if (restored && offered) writePanes(latest.current);
  }, [stored, restored, offered]);

  const layoutRatios = useMemo(
    () => ratiosFor(ratios, arrangement.layout),
    [ratios, arrangement.layout],
  );
  const changeRatios = useCallback((layout: LayoutId, next: Ratios) => {
    setRatios((old) => withRatios(old, layout, next));
  }, []);
  const resetRatios = useCallback((layout: LayoutId) => {
    setRatios((old) => withoutRatios(old, layout));
  }, []);

  return {
    panes,
    paneAt,
    paneNow,
    paneAround,
    arrangement,
    now,
    put,
    /** The focused pane: the keys, the menus and the chat act on it. */
    focused: paneAt(arrangement.focus),
    paneWith,
    filled,
    taken,
    focusPane,
    leaveAll,
    arrange,
    alone,
    aloneRef,
    setAlone,
    /** All the zones' ratios, and those of the layout shown. */
    ratios,
    layoutRatios,
    changeRatios,
    resetRatios,
    panesRef,
    /** Several zones, whether or not they all hold a note. */
    several: zoneCount(arrangement.layout) > 1,
  };
}

/** Shows nothing in a pane, and drops a note on its way into it. */
function empty(pane: NotePane): void {
  pane.begin(null);
  if (pane.noteRef.current !== null) pane.clear();
}

function refOf(note: StoredNote, folders: readonly FolderInfo[]): NoteRef | null {
  if (note.folderKey === "general") return { folder: { path: null }, id: note.id };
  const info = folders.find((each) => each.folderKey === note.folderKey);
  return info === undefined || info.path === null
    ? null
    : { folder: { path: info.path }, id: note.id };
}
