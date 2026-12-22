import { describe, expect, it } from "vitest";

import { DICTIONARIES } from "./allDictionaries";
import { NOTE_COLORS, isNoteColor, type NoteColor } from "./colors";
import { LANGUAGES } from "./i18n";
import cases from "./searchFilters.cases.json";
import {
  acceptSuggestion,
  matchesFilters,
  MAX_SUGGESTIONS,
  parseSearch,
  searchVocabulary,
  suggestFilters,
  type FilterRow,
  type SearchFilters,
  type SearchVocabulary,
} from "./searchFilters";

/** A case names only what it sets; the rest is off. */
const NO_FILTERS: SearchFilters = {
  colors: [],
  places: [],
  open: false,
  categories: [],
  pinned: false,
  archived: false,
  hasTasks: false,
};

/** The shared cases' vocabulary, the same the core's tests read. */
function caseVocabulary(): SearchVocabulary {
  return {
    colors: Object.entries(cases.vocabulary.colors).flatMap(([color, names]) =>
      isNoteColor(color) ? [{ color, names }] : [],
    ),
    privateNames: cases.vocabulary.privateNames,
    projects: cases.vocabulary.projects,
    categories: cases.vocabulary.categories,
  };
}

function caseRow(row: {
  color: string;
  onDesktop: boolean;
  project: string | null;
  categories?: string[];
  pinned?: boolean;
  archived?: boolean;
  hasTasks?: boolean;
}): FilterRow {
  if (!isNoteColor(row.color)) throw new Error(`no color: ${row.color}`);
  return {
    color: row.color,
    onDesktop: row.onDesktop,
    project: row.project,
    categories: row.categories ?? [],
    pinned: row.pinned ?? false,
    archived: row.archived ?? false,
    hasTasks: row.hasTasks ?? false,
  };
}

describe("search filters, the cases both searches share", () => {
  const vocabulary = caseVocabulary();

  it("knows every color", () => {
    expect(vocabulary.colors.map((each) => each.color)).toEqual(NOTE_COLORS);
  });

  it.each(cases.parse)("reads $query", ({ query, text, filters }) => {
    expect(parseSearch(query, vocabulary)).toEqual({
      text,
      filters: filters === null ? null : { ...NO_FILTERS, ...filters },
    });
  });

  it.each(cases.match)("$query on $row.color $row.project", ({ query, row, matches }) => {
    const { filters } = parseSearch(query, vocabulary);
    if (filters === null) throw new Error(`no filter in ${query}`);
    expect(matchesFilters(caseRow(row), filters)).toBe(matches);
  });
});

describe("search filters in the app's language", () => {
  it("take the keys, the names in the app's language and the person's own names", () => {
    const german = DICTIONARIES.de;
    const t = (key: keyof typeof german) => german[key];
    expect(t("color.sky")).not.toBe("Sky");
    const vocabulary = searchVocabulary(t, { sky: " Arbeit " }, ["Atlas-Web"]);
    const colorsOf = (query: string): readonly NoteColor[] =>
      parseSearch(query, vocabulary).filters?.colors ?? [];
    expect(colorsOf("color:sky")).toEqual(["sky"]);
    expect(colorsOf(`color:${t("color.sky")}`)).toEqual(["sky"]);
    expect(colorsOf("color:arbeit")).toEqual(["sky"]);
    expect(vocabulary.privateNames).toEqual(["private", t("level.private").toLowerCase()]);
    expect(vocabulary.projects).toEqual(["atlas-web"]);
  });

  it("explain themselves with words that work as filters in every language", () => {
    for (const language of LANGUAGES) {
      const dictionary = DICTIONARIES[language];
      const t = (key: keyof typeof dictionary) => dictionary[key];
      const words = Array.from(
        t("search.filtersTip").matchAll(/(color|in|open|category|is|has):(\S*)/gu),
      );
      expect(
        words.map((word) => word[0].replace(/:.*/u, ":")),
        language,
      ).toEqual(["color:", "in:", "open:", "category:", "is:", "is:", "has:"]);
      expect(
        words.slice(4).map((word) => word[0]),
        language,
      ).toEqual(["is:pinned", "is:archived", "has:tasks"]);
      // The category the tip names stands for any of the person's own.
      const named = (words[3]?.[2] ?? "").toLowerCase();
      const vocabulary = searchVocabulary(t, {}, [], [{ id: "c-1", name: named }]);
      const parsed = parseSearch(words.map((word) => word[0]).join(" "), vocabulary);
      expect(parsed.text, language).toBe("");
      expect(parsed.filters?.colors.length, language).toBe(1);
      expect(parsed.filters?.places[0]?.private, language).toBe(true);
      expect(parsed.filters?.open, language).toBe(true);
      expect(parsed.filters?.categories, language).toEqual(["c-1"]);
      expect(parsed.filters?.pinned, language).toBe(true);
      expect(parsed.filters?.archived, language).toBe(true);
      expect(parsed.filters?.hasTasks, language).toBe(true);
    }
  });

  it("name the person's categories by the start of their names, trimmed and in any case", () => {
    const t = (key: keyof (typeof DICTIONARIES)["en"]) => DICTIONARIES.en[key];
    const vocabulary = searchVocabulary(t, {}, [], [{ id: "a", name: "  Work Stuff " }]);
    expect(vocabulary.categories).toEqual([{ id: "a", name: "work stuff" }]);
    expect(parseSearch("category:WORK", vocabulary).filters?.categories).toEqual(["a"]);
  });
});

describe("suggesting filter words", () => {
  const names = { categories: ["Work Stuff", "Home"], projects: ["Hangar Note"] };

  it("completes the last word from the fixed words, categories, projects and colors", () => {
    expect(suggestFilters("is", names)).toEqual(["is:pinned", "is:archived"]);
    expect(suggestFilters("plan HAS", names)).toEqual(["has:tasks"]);
    expect(suggestFilters("category:w", names)).toEqual(["category:Work"]);
    expect(suggestFilters("category:", names)).toEqual(["category:Work", "category:Home"]);
    expect(suggestFilters("in:h", names)).toEqual(["in:Hangar"]);
    expect(suggestFilters("in:p", names)).toEqual(["in:private"]);
    expect(suggestFilters("color:le", names)).toEqual(["color:lemon"]);
    expect(suggestFilters("op", names)).toEqual(["open:"]);
  });

  it("offers nothing for a finished word, a short one, a word before the end or no match", () => {
    expect(suggestFilters("is:pinned", names)).toEqual([]);
    expect(suggestFilters("i", names)).toEqual([]);
    expect(suggestFilters("is:pinned ", names)).toEqual([]);
    expect(suggestFilters("", names)).toEqual([]);
    expect(suggestFilters("zzz", names)).toEqual([]);
  });

  it("lists a name once and at most MAX_SUGGESTIONS words", () => {
    expect(
      suggestFilters("category:h", { categories: ["Home", "home", "Home Office"], projects: [] }),
    ).toEqual(["category:Home"]);
    expect(suggestFilters("co", names).length).toBeLessThanOrEqual(MAX_SUGGESTIONS);
  });

  it("only offers words that are filters once complete", () => {
    const t = (key: keyof (typeof DICTIONARIES)["en"]) => DICTIONARIES.en[key];
    const vocabulary = searchVocabulary(
      t,
      {},
      names.projects,
      names.categories.map((name, index) => ({ id: `c${String(index)}`, name })),
    );
    for (const typed of ["is", "has", "op", "category:", "in:", "color:"]) {
      for (const word of suggestFilters(typed, names)) {
        const parsed = parseSearch(word, vocabulary);
        expect(parsed.filters, word).not.toBeNull();
      }
    }
  });

  it("puts the word in place of the last one, with a space unless it wants a value", () => {
    expect(acceptSuggestion("plan is", "is:pinned")).toBe("plan is:pinned ");
    expect(acceptSuggestion("co", "category:")).toBe("category:");
    expect(acceptSuggestion("op", "open:")).toBe("open: ");
    expect(acceptSuggestion("has", "has:tasks")).toBe("has:tasks ");
  });
});
