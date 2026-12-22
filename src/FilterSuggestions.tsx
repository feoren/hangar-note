// The list of filter words under a search field (ADR 0025): a listbox the field's combobox
// controls. Presentation only; the words and the keys come from `useFilterSuggestions`.

import type { MessageKey, Translate } from "./i18n";
import type { FilterSuggestions } from "./useFilterSuggestions";

/** The short line that says what a word does. */
function helpOf(word: string, t: Translate): string {
  const key: MessageKey = word.startsWith("is:pinned")
    ? "search.suggest.pinned"
    : word.startsWith("is:archived")
      ? "search.suggest.archived"
      : word.startsWith("has:")
        ? "search.suggest.tasks"
        : word.startsWith("open:")
          ? "search.suggest.open"
          : word.startsWith("category:")
            ? "search.suggest.category"
            : word.startsWith("color:")
              ? "search.suggest.color"
              : "search.suggest.place";
  return t(key);
}

export function FilterSuggestionList({
  s,
  t,
  className,
}: {
  s: FilterSuggestions;
  t: Translate;
  className: string;
}) {
  if (s.words.length === 0) return null;
  return (
    <ul className={className} id={s.listId} role="listbox" aria-label={t("search.suggestions")}>
      {s.words.map((word, index) => (
        <li
          key={word}
          id={`${s.listId}-${String(index)}`}
          role="option"
          aria-selected={index === s.active}
          className="filter-suggestion"
          onMouseDown={(event) => {
            // The field keeps the focus.
            event.preventDefault();
          }}
          onClick={() => {
            s.pick(word);
          }}
        >
          <span className="filter-suggestion-word">{word}</span>
          <span className="filter-suggestion-help">{helpOf(word, t)}</span>
        </li>
      ))}
    </ul>
  );
}
