// The state of the filter suggestions under a search field (ADR 0025): which word is chosen, and
// that the list was closed for the text as it stands. The words come from `suggestFilters`; the
// keys from `matchSuggestKey`. Shared by the notes area's field and the quick search.

import { useId, useState } from "react";

import { moveChoice } from "./quickSearch";
import { acceptSuggestion, suggestFilters, type SuggestionNames } from "./searchFilters";
import { matchSuggestKey, type KeyInfo } from "./shortcuts";

export interface FilterSuggestions {
  /** The words offered for the last word of the query; empty when none or closed. */
  words: readonly string[];
  /** The index of the chosen word, -1 while none is chosen. */
  active: number;
  /** The `id` of the list; its options are `${listId}-<index>`. */
  listId: string;
  /** The `id` of the chosen option, for `aria-activedescendant`. */
  activeId: string | undefined;
  /** Takes a word in place of the unfinished one. */
  pick: (word: string) => void;
  /** Handles Up, Down, Enter, Tab and Escape while the list is open; `true` when it did. */
  onKeyDown: (event: KeyInfo & { preventDefault: () => void }) => boolean;
}

export function useFilterSuggestions(
  query: string,
  setQuery: (next: string) => void,
  names: SuggestionNames,
): FilterSuggestions {
  const listId = useId();
  // Valid for one text only: typing on opens the list anew, with nothing chosen.
  const [state, setState] = useState<{ query: string; index: number; closed: boolean }>({
    query: "",
    index: -1,
    closed: false,
  });
  const current = state.query === query ? state : { query, index: -1, closed: false };
  const found = current.closed ? [] : suggestFilters(query, names);
  const active = found.length === 0 ? -1 : Math.min(current.index, found.length - 1);

  const pick = (word: string) => {
    setQuery(acceptSuggestion(query, word));
  };

  const onKeyDown: FilterSuggestions["onKeyDown"] = (event) => {
    if (found.length === 0) return false;
    const key = matchSuggestKey(event);
    if (key === null) return false;
    if (key === "up" || key === "down") {
      event.preventDefault();
      setState({ query, index: moveChoice(active, found.length, key), closed: false });
      return true;
    }
    if (key === "close") {
      event.preventDefault();
      setState({ query, index: -1, closed: true });
      return true;
    }
    // Enter and Tab keep their own meaning while no word is chosen.
    const word = found[active];
    if (word === undefined) return false;
    event.preventDefault();
    pick(word);
    return true;
  };

  return {
    words: found,
    active,
    listId,
    activeId: active >= 0 ? `${listId}-${String(active)}` : undefined,
    pick,
    onKeyDown,
  };
}
