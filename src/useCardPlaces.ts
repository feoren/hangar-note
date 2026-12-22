// The places of the cards on the free board (ADR 0039): shown at once, saved one write after the
// other, taken back with a sentence when a write fails. The rules are the pure functions of
// cardLayout.ts; what it needs from the notes area comes in as `CardPlacesEnv`.

import { useCallback, useEffect, useRef, useState } from "react";

import { isReadOnly, listArchive, listNotes, setNoteCards } from "./api";
import {
  editsFailed,
  editsLoaded,
  editsSaved,
  NO_EDITS,
  withEdits,
  type CardEdits,
  type CardPlace,
} from "./cardLayout";
import { errorMessage } from "./errors";
import type { Translate } from "./i18n";
import { noteKey, type NoteRef } from "./notes";
import type { Notice } from "./NoticeSlot";

/** Steps by keyboard are saved together, shortly after the last one. */
const KEY_SAVE_DELAY_MS = 400;
/** How long the cards glide after a move (`.paper-grid.gliding`, styles.css). */
const GLIDE_MS = 260;
/** The most places one command takes. */
const MAX_CARDS = 5000;

export interface PlacedNote extends NoteRef {
  card: CardPlace | null;
}

export interface CardPlacesEnv {
  t: Translate;
  inform: (notice: Notice) => void;
  report: (notice: Notice) => void;
  /** Takes the quiet notice away once its "Undo" was used. */
  dismiss: (notice: Notice) => void;
  /** Learns of notes that became read only, which has its own line. */
  fail: (error: unknown) => void;
  /** Writes saved places into the loaded rows. */
  store: (places: ReadonlyMap<string, CardPlace | null>) => void;
  reload: () => void;
}

interface Waiting {
  ref: NoteRef;
  card: CardPlace | null;
  turn: number;
}

/** The places of the notes that still exist, asked folder by folder. */
async function stillThere(part: readonly [string, Waiting][]): Promise<[string, Waiting][]> {
  const folders = new Map(part.map(([, { ref }]) => [ref.folder.path, ref.folder]));
  const found = new Set<string>();
  for (const folder of folders.values()) {
    // The archive keeps its notes' places too.
    const rows = await Promise.all([listNotes(folder), listArchive(folder)]);
    for (const { id } of rows.flat()) found.add(noteKey({ folder, id }));
  }
  return part.filter(([key]) => found.has(key));
}

/**
 * Saves a part and answers what it saved. The backend takes all of it or nothing, so one note
 * deleted meanwhile is left out and the others are laid down without it.
 */
async function savePart(part: readonly [string, Waiting][]): Promise<readonly [string, Waiting][]> {
  const save = (places: readonly [string, Waiting][]) =>
    setNoteCards(places.map(([, { ref, card }]) => ({ folder: ref.folder, id: ref.id, card })));
  try {
    await save(part);
    return part;
  } catch (error) {
    if (error !== "not-found") throw error;
    const kept = await stillThere(part);
    if (kept.length === 0 || kept.length === part.length) throw error;
    await save(kept);
    return kept;
  }
}

export function useCardPlaces(env: CardPlacesEnv) {
  const [edits, setEdits] = useState<CardEdits>(NO_EDITS);
  const [gliding, setGliding] = useState(false);
  /** The room is wide enough for a free board (CardBoard.tsx measures it). */
  const [free, setFree] = useState(false);
  const envRef = useRef(env);
  useEffect(() => {
    envRef.current = env;
  });
  const turn = useRef(0);
  const load = useRef(0);
  const waiting = useRef(new Map<string, Waiting>());
  const timer = useRef<number | null>(null);
  const glideTimer = useRef<number | null>(null);
  const queue = useRef<Promise<void>>(Promise.resolve());

  /** The cards glide to their next places instead of jumping there. */
  const glide = useCallback(() => {
    setGliding(true);
    if (glideTimer.current !== null) window.clearTimeout(glideTimer.current);
    glideTimer.current = window.setTimeout(() => {
      glideTimer.current = null;
      setGliding(false);
    }, GLIDE_MS);
  }, []);

  /** Sends what waits, after the writes before it. */
  const flush = useCallback(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
    if (waiting.current.size === 0) return;
    const batch = [...waiting.current];
    waiting.current = new Map();
    /** Of the places not saved yet. */
    const turns = new Map(batch.map(([key, each]) => [key, each.turn]));
    queue.current = queue.current.then(async () => {
      let anySaved = false;
      try {
        for (let at = 0; at < batch.length; at += MAX_CARDS) {
          const part = batch.slice(at, at + MAX_CARDS);
          const kept = await savePart(part);
          anySaved = true;
          // A part that is saved stays, also when a later one fails.
          const saved = new Map(kept.map(([key, each]) => [key, each.turn]));
          const gone = new Map(
            part.flatMap(([key, each]) => (saved.has(key) ? [] : [[key, each.turn] as const])),
          );
          const loads = load.current;
          envRef.current.store(new Map(kept.map(([key, each]) => [key, each.card])));
          setEdits((now) => editsFailed(editsSaved(now, saved, loads), gone));
          for (const [key] of part) turns.delete(key);
        }
      } catch (error) {
        const { t, fail, report, reload } = envRef.current;
        glide();
        setEdits((now) => editsFailed(now, turns));
        if (isReadOnly(error)) fail(error);
        const reason = errorMessage(error, "action");
        report({
          message: t(anySaved ? "cards.partlySaved" : "cards.notSaved"),
          detail: reason === null ? undefined : t(reason.key),
        });
        // A note may be gone, or the places changed elsewhere: show what is there now.
        reload();
      }
    });
  }, [glide]);

  // Nothing waits when the window goes to the background or the notes area goes away.
  useEffect(() => {
    window.addEventListener("blur", flush);
    return () => {
      window.removeEventListener("blur", flush);
      flush();
      if (glideTimer.current !== null) window.clearTimeout(glideTimer.current);
    };
  }, [flush]);

  /** Lays notes at new places (`null`: back into the columns). `soon`: a step by keyboard. */
  const place = useCallback(
    (changes: readonly PlacedNote[], soon = false) => {
      if (changes.length === 0) return;
      turn.current += 1;
      const mine = turn.current;
      for (const { folder, id, card } of changes) {
        waiting.current.set(noteKey({ folder, id }), { ref: { folder, id }, card, turn: mine });
      }
      glide();
      setEdits((now) =>
        withEdits(now, new Map(changes.map((each) => [noteKey(each), each.card])), mine),
      );
      if (!soon) {
        flush();
        return;
      }
      if (timer.current !== null) window.clearTimeout(timer.current);
      timer.current = window.setTimeout(flush, KEY_SAVE_DELAY_MS);
    },
    [flush, glide],
  );

  /** "Tidy up cards": forgets the places of these notes; "Undo" lays them back. */
  const tidy = (rows: readonly PlacedNote[]) => {
    const before = rows.filter((row) => row.card !== null);
    if (before.length === 0) return;
    place(before.map(({ folder, id }) => ({ folder, id, card: null })));
    const { t, inform, dismiss } = env;
    const notice: Notice = {
      message: t("cards.tidied"),
      action: {
        label: t("notes.undo"),
        run: () => {
          dismiss(notice);
          place(before);
        },
      },
    };
    inform(notice);
  };

  /** The rows with the places shown now. */
  const shown = <T extends PlacedNote>(rows: readonly T[]): readonly T[] =>
    edits.size === 0
      ? rows
      : rows.map((row) => {
          const edit = edits.get(noteKey(row));
          return edit === undefined ? row : { ...row, card: edit.card };
        });

  /** The list begins to load; the answer goes to `loaded` once its rows are set. */
  const loading = useCallback(() => {
    load.current += 1;
    return load.current;
  }, []);
  const loaded = useCallback((number: number) => {
    setEdits((now) => editsLoaded(now, number));
  }, []);

  return {
    free,
    setFree,
    gliding,
    glide,
    place,
    tidy,
    shown,
    loading,
    loaded,
  };
}
