// The sidebar's saved searches (ADR 0061), there only while there are some: a click opens one, a
// double click or F2 renames it in place, a right click or the menu keys open its menu, as for a
// category.

import { useRef, useState } from "react";

import { categoryNameProblem, MAX_CATEGORY_NAME_LENGTH, type NameProblem } from "./categories";
import { BookmarkIcon } from "./icons";
import { matchCategoryShortcut, endsComposition } from "./shortcuts";
import type { NotesModel } from "./useNotesArea";

export function SavedSearchList({
  m,
  entryProps,
  list,
  onOpened,
}: {
  m: NotesModel;
  entryProps: (key: string) => { "data-nav": string; tabIndex: number; onFocus: () => void };
  list: React.RefObject<HTMLElement | null>;
  onOpened: () => void;
}) {
  const { t, savedSearches } = m;
  const focusEntry = (key: string) => {
    requestAnimationFrame(() => {
      list.current?.querySelector<HTMLElement>(`[data-nav="${key}"]`)?.focus();
    });
  };

  return (
    <>
      <p className="nav-section" id="nav-searches">
        <span className="nav-section-label">{t("savedSearch.heading")}</span>
      </p>
      <ul className="nav-list" aria-labelledby="nav-searches">
        {savedSearches.list.map((search) => {
          const key = `search:${search.id}`;
          if (savedSearches.editing === search.id) {
            return (
              <li key={search.id}>
                <SearchRename
                  m={m}
                  id={search.id}
                  initial={search.name}
                  onDone={(value, refocus) => {
                    savedSearches.setEditing(null);
                    if (value !== null) savedSearches.rename(search.id, value);
                    if (refocus) focusEntry(key);
                  }}
                />
              </li>
            );
          }
          const current = m.view === "browse" && m.query.trim() === search.query;
          return (
            <li key={search.id}>
              <button
                type="button"
                className="nav-item"
                aria-current={current ? "true" : undefined}
                // Direction marks of the text would turn the lines around it too.
                title={`${search.name}\n${search.query.replace(/\p{Bidi_Control}/gu, "")}\n${t("savedSearch.hint")}`}
                {...entryProps(key)}
                onClick={() => {
                  m.openSavedSearch(search);
                  onOpened();
                }}
                onDoubleClick={() => {
                  savedSearches.startRename(search.id);
                }}
                onContextMenu={(event) => {
                  event.preventDefault();
                  m.openSearchMenu(search.id, event.currentTarget, {
                    x: event.clientX,
                    y: event.clientY,
                  });
                }}
                onKeyDown={(event) => {
                  const action = matchCategoryShortcut(event);
                  if (action === null) return;
                  event.preventDefault();
                  if (action === "rename") savedSearches.startRename(search.id);
                  else m.openSearchMenu(search.id, event.currentTarget);
                }}
              >
                <BookmarkIcon size={16} />
                <span className="nav-label">{search.name}</span>
              </button>
            </li>
          );
        })}
      </ul>
    </>
  );
}

/**
 * A saved search's name typed in place: Enter saves, Escape keeps the old one, leaving the field
 * saves a usable name. A name in use stays in the field with one sentence below it.
 */
function SearchRename({
  m,
  id,
  initial,
  onDone,
}: {
  m: NotesModel;
  id: string;
  initial: string;
  /** `value`: the name to save, `null` for none; `refocus`: finished with the keyboard. */
  onDone: (value: string | null, refocus: boolean) => void;
}) {
  const done = useRef(false);
  const [problem, setProblem] = useState<NameProblem | null>(null);
  const others = m.savedSearches.list;
  const errorId = `search-rename-error-${id}`;
  const shown = problem !== null && problem !== "empty";

  const finish = (value: string | null, refocus: boolean) => {
    if (done.current) return;
    done.current = true;
    onDone(value, refocus);
  };

  return (
    <div className="nav-search-rename">
      <input
        className="nav-rename"
        type="text"
        defaultValue={initial}
        aria-label={m.t("savedSearch.nameOf", { name: initial })}
        aria-invalid={shown}
        aria-describedby={shown ? errorId : undefined}
        maxLength={MAX_CATEGORY_NAME_LENGTH}
        autoComplete="off"
        spellCheck={false}
        // The person just chose to rename the search.
        autoFocus
        onFocus={(event) => {
          event.currentTarget.select();
        }}
        onChange={() => {
          setProblem(null);
        }}
        onKeyDown={(event) => {
          if (endsComposition(event.nativeEvent)) return;
          if (event.key === "Enter") {
            event.preventDefault();
            const value = event.currentTarget.value;
            const found = categoryNameProblem(value, others, id);
            if (found === "empty") finish(null, true);
            else if (found !== null) setProblem(found);
            else finish(value, true);
          } else if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            finish(null, true);
          }
        }}
        onBlur={(event) => {
          const value = event.currentTarget.value;
          finish(categoryNameProblem(value, others, id) === null ? value : null, false);
        }}
      />
      {shown && (
        <span className="nav-field-error" id={errorId} role="alert">
          {problem === "exists" ? m.t("savedSearch.exists") : m.t("savedSearch.invalidName")}
        </span>
      )}
    </div>
  );
}
