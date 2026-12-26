// The quick search over every program (ADR 0017), the view of the window labelled `search`: one
// field, the rows below it, a line of keys at the bottom. Typing searches the notes of every
// scope, an empty field shows the notes changed last; Up and Down choose, Enter or a click opens
// the note (in the notes area, or its sticky note when it lies on the desktop), Escape closes.
// Losing the focus closes it too, in the backend (windows.rs). The window may only search, open
// one note and close itself (capabilities/search.json); its look is all it reads of the settings.

import { useEffect, useId, useMemo, useRef, useState } from "react";

import {
  closeSearch,
  getSearchLook,
  openSearchHit,
  quickSearch,
  windowReady,
  type QuickHit,
} from "./api";
import { applyAppearance } from "./appearance";
import { swatchColor } from "./colors";
import { createTranslator, I18nContext, loadDictionary, useT, type Language } from "./i18n";
import { ArchiveIcon, DesktopIcon, ImageTextIcon, SearchIcon } from "./icons";
import { plainExcerpt } from "./noteText";
import type { Look } from "./looks";
import {
  latestOnly,
  levelText,
  MAX_SEARCH_CHARS,
  moveChoice,
  resolveSearchLook,
  SEARCH_DELAY_MS,
  viewOf,
  type SearchView,
} from "./quickSearch";
import { FilterSuggestionList } from "./FilterSuggestions";
import { endsComposition, matchSearchKey } from "./shortcuts";
import { useFilterSuggestions } from "./useFilterSuggestions";
import { SymbolMark } from "./symbolIcons";

/** The quick search knows no categories or projects (its window may only search): fixed words. */
const NO_NAMES = { categories: [], projects: [] };

const DARK_QUERY = "(prefers-color-scheme: dark)";

/** A row's excerpt as plain text, without the title it repeats. */
function excerptOf(hit: QuickHit): string {
  return plainExcerpt(hit.excerpt, hit.title);
}

function systemDark(): boolean {
  return typeof window !== "undefined" && window.matchMedia(DARK_QUERY).matches;
}

/** The search's own root: its look from the backend, then its language's texts, then the view. */
export function SearchRoot() {
  const [start, setStart] = useState<{ language: Language; look: Look } | null>(null);

  useEffect(() => {
    let live = true;
    void getSearchLook()
      .catch(() => ({ language: null, theme: "system" as const, look: "hangar" as const }))
      .then(async (stored) => {
        const resolved = resolveSearchLook(
          stored,
          systemDark(),
          typeof navigator === "undefined" ? undefined : navigator.language,
        );
        applyAppearance(resolved.appearance, resolved.accent);
        document.documentElement.lang = resolved.language;
        // A chunk that failed to load leaves the texts English rather than the window empty.
        await loadDictionary(resolved.language).catch(() => null);
        if (live) setStart({ language: resolved.language, look: resolved.look });
      });
    return () => {
      live = false;
    };
  }, []);

  const t = useMemo(() => createTranslator(start?.language ?? "en"), [start?.language]);
  if (start === null) return null;
  return (
    <I18nContext.Provider value={t}>
      <QuickSearch look={start.look} />
    </I18nContext.Provider>
  );
}

export function QuickSearch({ look }: { look: Look }) {
  const t = useT();
  const listId = useId();
  const [query, setQuery] = useState("");
  const [view, setView] = useState<SearchView>({ kind: "loading" });
  const [chosen, setChosen] = useState(-1);
  const latest = useRef(latestOnly());
  const shown = useRef(false);
  /** One note per window: a second Enter while the first opens does nothing. */
  const opening = useRef(false);

  useEffect(() => {
    const ticket = latest.current.next();
    const delay = query.trim() === "" ? 0 : SEARCH_DELAY_MS;
    const timer = window.setTimeout(() => {
      quickSearch(query)
        .then((rows) => {
          if (!latest.current.isLatest(ticket)) return;
          setView(viewOf(query, rows));
          setChosen(rows.length > 0 ? 0 : -1);
        })
        .catch(() => {
          if (latest.current.isLatest(ticket)) setView({ kind: "failed" });
        });
    }, delay);
    return () => {
      window.clearTimeout(timer);
    };
  }, [query]);

  // Shown once the first answer has rendered, so no empty frame flashes up.
  useEffect(() => {
    if (shown.current || view.kind === "loading") return;
    shown.current = true;
    void windowReady().catch(() => null);
  }, [view.kind]);

  const rows = view.kind === "rows" ? view.rows : [];

  const open = (hit: QuickHit | undefined) => {
    if (hit === undefined || opening.current) return;
    opening.current = true;
    openSearchHit(hit).catch(() => {
      // Gone meanwhile, or the store refused: say so and let the person pick again.
      opening.current = false;
      setView({ kind: "failed" });
    });
  };

  const suggestions = useFilterSuggestions(query, setQuery, NO_NAMES);
  const helpId = `${listId}-help`;
  const activeId =
    suggestions.activeId ??
    (chosen >= 0 && chosen < rows.length ? `${listId}-${String(chosen)}` : undefined);

  return (
    <div className="quick-search" data-look={look}>
      <div className="quick-search-field">
        <SearchIcon size={18} />
        <input
          type="text"
          role="combobox"
          aria-expanded={rows.length > 0 || suggestions.words.length > 0}
          aria-controls={suggestions.words.length > 0 ? `${listId} ${suggestions.listId}` : listId}
          aria-describedby={helpId}
          aria-activedescendant={activeId}
          aria-autocomplete="list"
          aria-label={t("search.label")}
          placeholder={t("search.label")}
          // The filters (ADR 0025), told once the pointer rests on the field.
          title={t("search.filtersTip")}
          maxLength={MAX_SEARCH_CHARS}
          spellCheck={false}
          autoComplete="off"
          // The window exists to be typed into.
          autoFocus
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
          onKeyDown={(event) => {
            if (endsComposition(event.nativeEvent)) return;
            if (suggestions.onKeyDown(event)) return;
            const key = matchSearchKey(event);
            if (key === null) return;
            event.preventDefault();
            if (key === "close") void closeSearch().catch(() => null);
            else if (key === "open") open(rows[chosen]);
            else setChosen((index) => moveChoice(index, rows.length, key));
          }}
        />
      </div>
      <span id={helpId} className="sr-only">
        {t("search.filtersTip")}
      </span>
      <div className="quick-search-body">
        <FilterSuggestionList s={suggestions} t={t} className="quick-search-list filter-list" />
        {view.kind === "rows" && (
          <>
            <div className="quick-search-heading" id={`${listId}-heading`}>
              {view.searched ? t("search.results") : t("search.recent")}
            </div>
            <ul
              className="quick-search-list"
              id={listId}
              role="listbox"
              aria-labelledby={`${listId}-heading`}
            >
              {view.rows.map((hit, index) => (
                <li
                  key={`${hit.shared ? "shared" : "own"}-${hit.folderKey}-${hit.id}`}
                  id={`${listId}-${String(index)}`}
                  role="option"
                  aria-selected={index === chosen && suggestions.active < 0}
                  className="quick-search-row"
                  onMouseMove={() => {
                    if (index !== chosen) setChosen(index);
                  }}
                  onMouseDown={(event) => {
                    // The field keeps the focus, so the window does not count as left.
                    event.preventDefault();
                  }}
                  onClick={() => {
                    open(hit);
                  }}
                >
                  <span
                    className="quick-search-dot"
                    style={{ background: swatchColor(hit.color) }}
                    aria-hidden="true"
                  />
                  <span className="quick-search-text">
                    <span className="quick-search-line">
                      <span className="quick-search-title">
                        <SymbolMark symbol={hit.symbol} />
                        {hit.title}
                      </span>
                      <span className="quick-search-level">{levelText(hit, t)}</span>
                      {hit.archived && (
                        <span className="quick-search-desk" title={t("archive.mark")}>
                          <ArchiveIcon size={14} />
                          <span className="sr-only">{t("archive.mark")}</span>
                        </span>
                      )}
                      {hit.fromImage === true && (
                        <span className="quick-search-desk" title={t("imageText.found")}>
                          <ImageTextIcon size={14} />
                          <span className="sr-only">{t("imageText.found")}</span>
                        </span>
                      )}
                      {hit.onDesktop && (
                        <span className="quick-search-desk" title={t("notes.onDesktop")}>
                          <DesktopIcon size={14} />
                          <span className="sr-only">{t("notes.onDesktop")}</span>
                        </span>
                      )}
                    </span>
                    {excerptOf(hit) !== "" && (
                      <span className="quick-search-excerpt">{excerptOf(hit)}</span>
                    )}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
        {view.kind === "empty" && (
          <p className="quick-search-note" role="status">
            {view.searched ? t("search.none") : t("search.empty")}
          </p>
        )}
        {view.kind === "failed" && (
          <p className="quick-search-note is-error" role="alert">
            {t("search.failed")}
          </p>
        )}
      </div>
      <div className="quick-search-foot" aria-hidden="true">
        {t("search.hint", { enter: t("key.enter"), escape: t("key.escape") })}
      </div>
    </div>
  );
}
