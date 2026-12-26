// Saving the search field's text (ADR 0061): a bookmark in the field, and below it the name,
// proposed from the text. Enter saves, Escape leaves it. Only the notes list's search has it: the
// searches inside a note, of locked notes and of the command search are never stored.

import { useId, useState } from "react";

import { BookmarkIcon } from "./icons";
import { MAX_CATEGORY_NAME_LENGTH } from "./categories";
import { suggestedSearchName } from "./savedSearch";
import type { NotesModel } from "./useNotesArea";
import { endsComposition } from "./shortcuts";

export function SaveSearchButton({ m }: { m: NotesModel }) {
  const { t, savedSearches } = m;
  if (!savedSearches.canSave) return null;
  const query = m.query.trim();
  const found = savedSearches.list.find((search) => search.query === query);
  const label =
    found === undefined ? t("savedSearch.save") : t("savedSearch.saved", { name: found.name });
  return (
    <button
      type="button"
      className="icon-button search-save"
      aria-label={label}
      title={label}
      aria-disabled={found === undefined ? undefined : true}
      aria-expanded={savedSearches.naming === query}
      onClick={() => {
        if (found === undefined) savedSearches.ask(query);
      }}
    >
      <BookmarkIcon size={12} filled={found !== undefined} />
    </button>
  );
}

export function SaveSearchForm({ m }: { m: NotesModel }) {
  const { t, savedSearches } = m;
  const [empty, setEmpty] = useState(false);
  const errorId = useId();
  const filtered = m.colors.size > 0 || m.chosenCategories.size > 0;
  const close = () => {
    savedSearches.ask(null);
    m.focusSearch();
  };
  return (
    <form
      className="save-search"
      aria-label={t("savedSearch.save")}
      onSubmit={(event) => {
        event.preventDefault();
        const field = event.currentTarget.elements.namedItem("name");
        if (!(field instanceof HTMLInputElement)) return;
        if (field.value.trim() === "") {
          setEmpty(true);
          field.focus();
          return;
        }
        savedSearches.save(field.value);
        m.focusSearch();
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || endsComposition(event.nativeEvent)) return;
        event.preventDefault();
        event.stopPropagation();
        close();
      }}
    >
      <label className="save-search-label">
        {t("savedSearch.nameLabel")}
        <input
          className="nav-rename"
          type="text"
          name="name"
          defaultValue={suggestedSearchName(m.query)}
          maxLength={MAX_CATEGORY_NAME_LENGTH}
          autoComplete="off"
          spellCheck={false}
          aria-invalid={empty}
          aria-describedby={empty ? errorId : undefined}
          onChange={() => {
            setEmpty(false);
          }}
          // The person just asked to name the search.
          autoFocus
          onFocus={(event) => {
            event.currentTarget.select();
          }}
        />
      </label>
      {empty && (
        <span className="nav-field-error" id={errorId} role="alert">
          {t("savedSearch.invalidName")}
        </span>
      )}
      {filtered && <p className="save-search-note">{t("savedSearch.textOnly")}</p>}
      <span className="save-search-actions">
        <button type="button" className="link-button" onClick={close}>
          {t("savedSearch.cancel")}
        </button>
        <button type="submit" className="primary-button">
          {t("savedSearch.confirm")}
        </button>
      </span>
    </form>
  );
}
