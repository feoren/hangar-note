// The saved searches of the notes area (ADR 0061): read on start and on focus, saved from the
// search field, renamed and deleted from the sidebar. The rules (limits, names, what survives a
// newer build) live in the core; this hook asks and shows.

import { useCallback, useEffect, useState } from "react";

import {
  createSavedSearch,
  deleteSavedSearch,
  listSavedSearches,
  renameSavedSearch,
  restoreSavedSearch,
  type SavedSearch,
} from "./api";
import type { Translate } from "./i18n";
import type { Notice } from "./NoticeSlot";

export interface SavedSearchesEnv {
  t: Translate;
  writable: boolean;
  inform: (notice: Notice) => void;
  fail: (error: unknown) => void;
}

export function useSavedSearches({ t, writable, inform, fail }: SavedSearchesEnv) {
  const [list, setList] = useState<SavedSearch[]>([]);
  /** The search text a name is being asked for, `null` while no one is. */
  const [naming, setNaming] = useState<string | null>(null);
  /** The saved search whose name is edited in place. */
  const [editing, setEditing] = useState<string | null>(null);

  const reload = useCallback(() => {
    void listSavedSearches()
      .then((found) => {
        setList(Array.isArray(found) ? found : []);
      })
      // An older backend has none.
      .catch(() => null);
  }, []);
  useEffect(() => {
    reload();
    window.addEventListener("focus", reload);
    return () => {
      window.removeEventListener("focus", reload);
    };
  }, [reload]);

  /** Whether they can change now; says why when not. */
  const check = () => {
    if (!writable) inform({ message: t("savedSearch.readOnly") });
    return writable;
  };

  return {
    list,
    naming,
    editing,
    setEditing,
    writable: check,
    /** Whether the search field offers to save. */
    canSave: writable,
    ask: setNaming,
    /** A new saved search of the text a name was asked for. */
    save: (name: string) => {
      if (naming === null) return;
      setNaming(null);
      void createSavedSearch(name, naming)
        .then((made) => {
          setList((old) => [...old.filter((each) => each.id !== made.id), made]);
        })
        .catch(fail);
    },
    startRename: (id: string) => {
      if (check()) setEditing(id);
    },
    rename: (id: string, name: string) => {
      const old = list.find((each) => each.id === id);
      if (old === undefined || old.name === name.trim()) return;
      void renameSavedSearch(id, name)
        .then((renamed) => {
          setList((all) => all.map((each) => (each.id === renamed.id ? renamed : each)));
        })
        .catch(fail);
    },
    /** Deletes a saved search, never a note; the notice offers to undo it. */
    remove: (id: string) => {
      const search = list.find((each) => each.id === id);
      if (search === undefined || !check()) return;
      void deleteSavedSearch(id)
        .then(() => {
          setList((old) => old.filter((each) => each.id !== id));
          inform({
            message: t("savedSearch.deleted", { name: search.name }),
            action: {
              label: t("notes.undo"),
              run: () => {
                void restoreSavedSearch(id).then(reload).catch(fail);
              },
            },
          });
        })
        .catch(fail);
    },
  };
}
