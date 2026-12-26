import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it, vi } from "vitest";

import { DICTIONARIES } from "./allDictionaries";
import {
  detectLanguage,
  isLanguage,
  LANGUAGE_NAMES,
  LANGUAGES,
  loadDictionary,
  loadedDictionary,
  placeholders,
  pluralKey,
  translate,
  UNTITLED_TITLES,
} from "./i18n";

const de = DICTIONARIES.de;
/** U+2013 and U+2014, built from their codes so this file does not contain them. */
const DASHES = new RegExp(`[${String.fromCharCode(0x2013, 0x2014)}]`);
const deKeys = Object.keys(de).sort();

describe("dictionaries", () => {
  it("name the sidebar's project list apart from the Project level in every language", () => {
    for (const language of LANGUAGES) {
      const words = DICTIONARIES[language];
      expect(words["nav.projects"], language).not.toBe(words["level.project"]);
    }
  });

  it("exist for the twelve languages of Hangar and only for those", () => {
    expect([...LANGUAGES].sort()).toEqual(
      ["de", "el", "en", "es", "fr", "it", "ja", "pl", "pt", "ru", "tr", "zh"].sort(),
    );
    expect(Object.keys(DICTIONARIES).sort()).toEqual([...LANGUAGES].sort());
    expect(Object.keys(LANGUAGE_NAMES).sort()).toEqual([...LANGUAGES].sort());
  });

  it("have exactly the keys of the German one in every language", () => {
    for (const language of LANGUAGES) {
      expect(Object.keys(DICTIONARIES[language]).sort(), language).toEqual(deKeys);
    }
  });

  it("name every key once, because JSON silently keeps only the last one", () => {
    for (const language of LANGUAGES) {
      const file = readFileSync(
        join(import.meta.dirname, "..", "i18n", `${language}.json`),
        "utf8",
      );
      const keys = [...file.matchAll(/^ {2}"([^"]+)":/gm)].map((match) => match[1]);
      expect(keys.length, language).toBeGreaterThan(1000);
      expect(
        keys.filter((key, at) => keys.indexOf(key) !== at),
        language,
      ).toEqual([]);
    }
  });

  it("have no empty text and the same placeholders as German", () => {
    for (const language of LANGUAGES) {
      const dictionary = new Map(Object.entries(DICTIONARIES[language]));
      for (const [key, source] of Object.entries(de)) {
        const text = dictionary.get(key) ?? "";
        expect(text.trim(), `${language} ${key}`).not.toBe("");
        expect(placeholders(text), `${language} ${key}`).toEqual(placeholders(source));
      }
    }
  });

  it("use no en or em dash", () => {
    for (const language of LANGUAGES) {
      for (const [key, text] of Object.entries(DICTIONARIES[language])) {
        expect(DASHES.test(text), `${language} ${key}`).toBe(false);
      }
    }
  });

  it("address the reader with du in German", () => {
    const texts = Object.values(de).join(" ");
    expect(texts).not.toMatch(/\b(Sie|Ihre?n?)\b/);
    expect(texts).toMatch(/\bVersuch es\b|\bLeg\b|\bTipp\b/);
  });

  it("translate every key the code uses", () => {
    const used = new Set<string>();
    const dir = join(import.meta.dirname, ".");
    for (const file of readdirSync(dir)) {
      if (!/\.tsx?$/.test(file) || file.endsWith(".test.ts") || file.endsWith(".test.tsx"))
        continue;
      const source = readFileSync(join(dir, file), "utf8");
      for (const match of source.matchAll(/\bt\("([\w.]+)"/g)) used.add(match[1] ?? "");
    }
    expect(used.size).toBeGreaterThan(20);
    for (const key of used) expect(deKeys, key).toContain(key);
  });
});

describe("loading", () => {
  it("loads each language as the dictionary of its file, once", async () => {
    for (const language of LANGUAGES) {
      const first = await loadDictionary(language);
      expect(first, language).toEqual(DICTIONARIES[language]);
      expect(await loadDictionary(language), language).toBe(first);
      expect(loadedDictionary(language), language).toBe(first);
    }
  });

  it("keeps the app's modules to English plus one chunk per language", () => {
    const dir = join(import.meta.dirname, ".");
    for (const file of readdirSync(dir)) {
      if (!/\.tsx?$/.test(file) || /\.test\.tsx?$/.test(file) || file === "testSetup.ts") continue;
      const source = readFileSync(join(dir, file), "utf8");
      expect(source, file).not.toMatch(/from "\.\/allDictionaries"/);
      const statics = [...source.matchAll(/^import \w+ from "\.\.\/i18n\/(\w+)\.json";$/gm)];
      const allowed = file === "allDictionaries.ts" ? LANGUAGES.length : file === "i18n.ts" ? 1 : 0;
      expect(statics.length, file).toBe(allowed);
      if (file === "i18n.ts") expect(statics[0]?.[1]).toBe("en");
    }
  });

  it("speaks English until the chosen language has loaded", async () => {
    vi.resetModules();
    const fresh = await import("./i18n");
    expect(fresh.loadedDictionary("de")).toBeUndefined();
    expect(fresh.translate("de", "tray.quit")).toBe("Quit");
    const t = fresh.createTranslator("de");
    await fresh.loadDictionary("de");
    expect(t("tray.quit")).toBe("Beenden");
    expect(fresh.loadedDictionary("fr")).toBeUndefined();
  });

  it("names a new note in every language without loading them", () => {
    const titles = new Set(LANGUAGES.map((language) => DICTIONARIES[language]["notes.untitled"]));
    expect(new Set(UNTITLED_TITLES)).toEqual(titles);
    expect(UNTITLED_TITLES.length).toBe(titles.size);
  });
});

describe("translate", () => {
  it("fills placeholders and leaves unknown ones", () => {
    expect(translate("de", "notes.noHits", { query: "Milch" })).toBe(
      "Keine Notiz enthält „Milch“.",
    );
    expect(translate("en", "notes.deletedAgo")).toBe("Deleted {time}");
  });
});

describe("detectLanguage", () => {
  it("uses the primary subtag and falls back to English", () => {
    expect(detectLanguage("de-AT")).toBe("de");
    expect(detectLanguage("pt-BR")).toBe("pt");
    expect(detectLanguage("zh-Hant-TW")).toBe("zh");
    expect(detectLanguage("nl")).toBe("en");
    expect(detectLanguage(undefined)).toBe("en");
    expect(isLanguage("ja")).toBe(true);
    expect(isLanguage("xx")).toBe(false);
  });
});

describe("pluralKey", () => {
  it("finds a .other for every .one and a .one for every .other", () => {
    const ones = deKeys.filter((key) => key.endsWith(".one")).map((key) => key.slice(0, -4));
    const others = deKeys.filter((key) => key.endsWith(".other")).map((key) => key.slice(0, -6));
    expect(ones.length).toBeGreaterThan(0);
    expect(ones).toEqual(others);
  });

  it("picks the form a count takes in each language", () => {
    expect(pluralKey("en", "footer.chars", 1)).toBe("footer.chars.one");
    expect(pluralKey("en", "footer.chars", 0)).toBe("footer.chars.other");
    expect(pluralKey("en", "footer.chars", 2)).toBe("footer.chars.other");
    // French and Brazilian Portuguese use the singular for zero as well.
    expect(pluralKey("fr", "footer.chars", 0)).toBe("footer.chars.one");
    expect(pluralKey("pt", "footer.chars", 0)).toBe("footer.chars.one");
    // Russian "one" also covers 21; the pair is worded so that both forms read right.
    expect(pluralKey("ru", "footer.chars", 21)).toBe("footer.chars.one");
    expect(pluralKey("ja", "footer.chars", 1)).toBe("footer.chars.other");
  });
});
