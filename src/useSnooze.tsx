// Putting notes away until a day, for the notes area (ADR 0074): the menu entry, the dialog's
// choice with "Undo", and marking a note that is back as seen once it is opened. What the notes
// area owns (the open note, notices, the list) comes in as `SnoozeEnv`.

import { useEffect, useRef, useState } from "react";

import { seeNoteSnooze, setNoteSnooze, type Snooze } from "./api";
import type { Language, Translate } from "./i18n";
import { LaterIcon } from "./icons";
import { noteKey, type NoteRef } from "./notes";
import type { Notice } from "./NoticeSlot";
import type { MenuItem } from "./PopupMenu";
import { isAway, isBack, snoozeDate } from "./snooze";

export interface SnoozeEnv {
  t: Translate;
  language: Language;
  today: string;
  writable: boolean;
  /** The note open in the editor. */
  open: NoteRef | null;
  /** The snooze of a note the list or the search shows, `null` for none. */
  snoozeOf: (ref: NoteRef) => Snooze | null;
  /** The snooze of `ref` changed here: an open note keeps it beside its text. */
  changed: (ref: NoteRef, snooze: Snooze | null) => void;
  /** Saves the open note if it is `ref`; `gone` when it was empty and is dropped. */
  release: (ref: NoteRef) => Promise<{ ok: boolean; gone: boolean }>;
  /** Closes the editor if it shows `ref`. */
  close: (ref: NoteRef) => Promise<void>;
  reload: () => Promise<void>;
  inform: (notice: Notice) => void;
  dismiss: (notice: Notice) => void;
  fail: (error: unknown) => void;
  focusRow: (key: string | null) => void;
  neighbourKey: (ref: NoteRef) => string | null;
}

export interface SnoozeTarget {
  ref: NoteRef;
  title: string;
  snooze: Snooze | null;
}

export function useSnooze(env: SnoozeEnv) {
  const [target, setTarget] = useState<SnoozeTarget | null>(null);
  /** Counts the changes, for the page of the notes that are away. */
  const [changes, setChanges] = useState(0);
  const envRef = useRef(env);
  useEffect(() => {
    envRef.current = env;
  });

  const done = async () => {
    setChanges((n) => n + 1);
    await envRef.current.reload();
  };

  /** Puts the note away until `day`, or brings it back with `null`; then the notice with "Undo". */
  const put = async (ref: NoteRef, title: string, day: string | null): Promise<void> => {
    const e = envRef.current;
    try {
      const away = day !== null && day > e.today;
      const next = away ? e.neighbourKey(ref) : null;
      if (away) {
        const released = await e.release(ref);
        if (!released.ok) return;
        if (released.gone) {
          await done();
          return;
        }
      }
      const before = await setNoteSnooze(ref.folder, ref.id, day === null ? null : { until: day });
      if (away) await e.close(ref);
      else e.changed(ref, day === null ? null : { until: day });
      await done();
      const notice: Notice = {
        message:
          day === null
            ? e.t("snooze.back", { title })
            : e.t("snooze.done", { title, date: snoozeDate(day, e.language, e.today) }),
        action: {
          label: e.t("notes.undo"),
          run: () => {
            envRef.current.dismiss(notice);
            void setNoteSnooze(ref.folder, ref.id, before)
              .then(() => {
                envRef.current.changed(ref, before);
                return done();
              })
              .then(() => {
                requestAnimationFrame(() => {
                  envRef.current.focusRow(noteKey(ref));
                });
              })
              .catch(envRef.current.fail);
          },
        },
      };
      e.inform(notice);
      if (away) {
        requestAnimationFrame(() => {
          envRef.current.focusRow(next);
        });
      }
    } catch (error) {
      e.fail(error);
    }
  };

  // A note that is back was seen once it is opened: its mark ends with that day.
  const { open } = env;
  const openKey = open === null ? null : noteKey(open);
  const openSnooze = open === null ? null : env.snoozeOf(open);
  const unseen = openSnooze !== null && openSnooze.seen == null && isBack(openSnooze, env.today);
  useEffect(() => {
    const { open: shown, writable } = envRef.current;
    if (!unseen || !writable || shown === null) return;
    void seeNoteSnooze(shown.folder, shown.id)
      .then(done)
      .catch(() => null);
    // Once per opening of a note that is back.
  }, [openKey, unseen]);

  /** The entry of a note's menu and of the command search. */
  const menuItems = (ref: NoteRef, title: string, archived: boolean): MenuItem[] => {
    const { t, writable, today, snoozeOf } = env;
    if (!writable || archived) return [];
    const snooze = snoozeOf(ref);
    return [
      {
        type: "action",
        key: "snooze",
        label: t(isAway(snooze, today) ? "snooze.change" : "snooze.menu"),
        icon: <LaterIcon size={14} />,
        run: () => {
          setTarget({ ref, title, snooze });
        },
      },
    ];
  };

  return {
    target,
    changes,
    menuItems,
    openDialog: setTarget,
    closeDialog: () => {
      setTarget(null);
    },
    choose: (day: string | null) => {
      if (target === null) return;
      setTarget(null);
      void put(target.ref, target.title, day);
    },
    put,
  };
}

export type SnoozeModel = ReturnType<typeof useSnooze>;
