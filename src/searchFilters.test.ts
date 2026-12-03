import { describe, expect, it } from "vitest";

import { DICTIONARIES } from "./allDictionaries";
import { NOTE_COLORS, isNoteColor, type NoteColor } from "./colors";
import { LANGUAGES } from "./i18n";
import cases from "./searchFilters.cases.json";
import {
  matchesFilters,
  parseSearch,
  searchVocabulary,
  type FilterRow,
  type SearchVocabulary,
} from "./searchFilters";

/** The shared cases' vocabulary, the same the core's tests read. */
function caseVocabulary(): SearchVocabulary {
  return {
    colors: Object.entries(cases.vocabulary.colors).flatMap(([color, names]) =>
      isNoteColor(color) ? [{ color, names }] : [],
    ),
    privateNames: cases.vocabulary.privateNames,
    projects: cases.vocabulary.projects,
  };
}

function caseRow(row: { color: string; onDesktop: boolean; project: string | null }): FilterRow {
  if (!isNoteColor(row.color)) throw new Error(`no color: ${row.color}`);
  return { color: row.color, onDesktop: row.onDesktop, project: row.project };
}

describe("search filters, the cases both searches share", () => {
  const vocabulary = caseVocabulary();

  it("knows every color", () => {
    expect(vocabulary.colors.map((each) => each.color)).toEqual(NOTE_COLORS);
  });

  it.each(cases.parse)("reads $query", ({ query, text, filters }) => {
    expect(parseSearch(query, vocabulary)).toEqual({ text, filters });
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
      const words = Array.from(t("search.filtersTip").matchAll(/(color|in|open):(\S*)/gu));
      expect(
        words.map((word) => word[1]),
        language,
      ).toEqual(["color", "in", "open"]);
      const vocabulary = searchVocabulary(t, {}, []);
      const parsed = parseSearch(words.map((word) => word[0]).join(" "), vocabulary);
      expect(parsed.text, language).toBe("");
      expect(parsed.filters?.colors.length, language).toBe(1);
      expect(parsed.filters?.places[0]?.private, language).toBe(true);
      expect(parsed.filters?.open, language).toBe(true);
    }
  });
});
