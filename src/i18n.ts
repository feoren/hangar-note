// UI texts. The dictionaries live in `i18n/<language>.json` at the repository root, one flat
// object per language, so the Rust core (`crates/hangar-note-core/src/i18n.rs`, for the heading
// of a captured text) reads the same files. English defines the keys; every other dictionary is
// typed as `Record<MessageKey, string>`, so a missing key is a type error, and i18n.test.ts checks
// that no language has extra keys. Same twelve languages as Hangar. Placeholders: `{name}`, identical in
// all languages (checked by i18n.test.ts).
//
// Only English is part of every window's code; it is also the text of any key while another
// language is still loading. Each other language is a chunk of its own, loaded once it is chosen
// (`loadDictionary`), so a window carries one dictionary instead of twelve.
//
// Form of address: informal "you" wherever software in that language uses it (de "du", en, es,
// fr, el, it, pl, pt, ru, tr); Japanese and Chinese stay neutrally polite. Portuguese means
// Brazilian Portuguese (pt-BR), as in Hangar.

import { createContext, useContext } from "react";

import en from "../i18n/en.json";

export type Language =
  "de" | "en" | "el" | "es" | "fr" | "it" | "ja" | "pl" | "pt" | "ru" | "tr" | "zh";

/** Order of the picker: German and English first, then by language code (as in Hangar). */
export const LANGUAGES: readonly Language[] = [
  "de",
  "en",
  "el",
  "es",
  "fr",
  "it",
  "ja",
  "pl",
  "pt",
  "ru",
  "tr",
  "zh",
];

export type MessageKey = keyof typeof en;

export type Dictionary = Readonly<Record<MessageKey, string>>;

/**
 * The loaders of the other languages. Each names its file literally, so Vite makes one chunk per
 * language; the return type makes a missing key a type error, as a static import did.
 */
const LOADERS: Record<Exclude<Language, "en">, () => Promise<Dictionary>> = {
  de: () => import("../i18n/de.json").then((module): Dictionary => module.default),
  el: () => import("../i18n/el.json").then((module): Dictionary => module.default),
  es: () => import("../i18n/es.json").then((module): Dictionary => module.default),
  fr: () => import("../i18n/fr.json").then((module): Dictionary => module.default),
  it: () => import("../i18n/it.json").then((module): Dictionary => module.default),
  ja: () => import("../i18n/ja.json").then((module): Dictionary => module.default),
  pl: () => import("../i18n/pl.json").then((module): Dictionary => module.default),
  pt: () => import("../i18n/pt.json").then((module): Dictionary => module.default),
  ru: () => import("../i18n/ru.json").then((module): Dictionary => module.default),
  tr: () => import("../i18n/tr.json").then((module): Dictionary => module.default),
  zh: () => import("../i18n/zh.json").then((module): Dictionary => module.default),
};

const english: Dictionary = en;
const loaded = new Map<Language, Dictionary>([["en", english]]);
const loading = new Map<Language, Promise<Dictionary>>();

/** The dictionary of `language` once loaded, `undefined` before. */
export function loadedDictionary(language: Language): Dictionary | undefined {
  return loaded.get(language);
}

/**
 * Loads the dictionary of `language` once; later calls get the same one. A chunk that fails to
 * load is tried again on the next call, and the texts stay English meanwhile.
 */
export function loadDictionary(language: Language): Promise<Dictionary> {
  const known = loaded.get(language);
  if (known !== undefined) return Promise.resolve(known);
  const pending = loading.get(language);
  if (pending !== undefined) return pending;
  const loader = language === "en" ? () => Promise.resolve(english) : LOADERS[language];
  const next = loader()
    .then((dictionary) => {
      loaded.set(language, dictionary);
      return dictionary;
    })
    .finally(() => {
      loading.delete(language);
    });
  loading.set(language, next);
  return next;
}

/**
 * "Note" in every language (`notes.untitled`), so a title created in another language also counts
 * as new without loading every dictionary. i18n.test.ts holds it to the dictionaries.
 */
export const UNTITLED_TITLES: readonly string[] = [
  "Notiz",
  "Note",
  "Σημείωση",
  "Nota",
  "メモ",
  "Notatka",
  "Заметка",
  "Not",
  "笔记",
];

/** Native names of the languages, the same in every UI, so you can find your own. */
export const LANGUAGE_NAMES: Record<Language, string> = {
  de: "Deutsch",
  en: "English",
  el: "Ελληνικά",
  es: "Español",
  fr: "Français",
  it: "Italiano",
  ja: "日本語",
  pl: "Polski",
  pt: "Português",
  ru: "Русский",
  tr: "Türkçe",
  zh: "简体中文",
};

export type Params = Readonly<Record<string, string | number>>;
export type Translate = (key: MessageKey, params?: Params) => string;

/** The text of `key` in `language`, in English while that language has not loaded. */
export function translate(language: Language, key: MessageKey, params?: Params): string {
  const text = (loaded.get(language) ?? english)[key];
  if (!params) return text;
  return text.replace(/\{(\w+)\}/g, (match, name: string) => {
    const value = params[name];
    return value === undefined ? match : String(value);
  });
}

export function createTranslator(language: Language): Translate {
  return (key, params) => translate(language, key, params);
}

/**
 * Texts with a number come as a pair, `<base>.one` and `<base>.other`, in every language: "one"
 * is the form for one thing (or 0 and 1 in French and Portuguese, as CLDR says), "other" the form
 * for everything else. Languages with more forms (Polish, Russian) word the pair so that "other"
 * reads right for every other count; languages with one form give both the same text.
 */
export type PluralKey = {
  [K in MessageKey]: K extends `${infer Base}.one`
    ? `${Base}.other` extends MessageKey
      ? Base
      : never
    : never;
}[MessageKey];

const pluralRules = new Map<Language, Intl.PluralRules>();

/** The key of `base` in the form `count` takes in `language`. */
export function pluralKey(language: Language, base: PluralKey, count: number): MessageKey {
  let rules = pluralRules.get(language);
  if (rules === undefined) {
    rules = new Intl.PluralRules(language);
    pluralRules.set(language, rules);
  }
  return rules.select(count) === "one" ? `${base}.one` : `${base}.other`;
}

/**
 * Language from a BCP 47 tag such as `de-AT` or `zh-Hant-TW`: only the primary subtag counts.
 * Chinese in any variant maps to Simplified Chinese; unknown languages map to English.
 */
export function detectLanguage(tag: string | undefined): Language {
  const primary = tag?.trim().toLowerCase().split(/[-_]/)[0];
  return LANGUAGES.find((language) => language === primary) ?? "en";
}

export function isLanguage(value: unknown): value is Language {
  return LANGUAGES.some((language) => language === value);
}

/** Placeholder names of a text, sorted (for the completeness check). */
export function placeholders(text: string): string[] {
  return Array.from(text.matchAll(/\{(\w+)\}/g), (m) => m[1] ?? "").sort();
}

export const I18nContext = createContext<Translate>(createTranslator("en"));

export function useT(): Translate {
  return useContext(I18nContext);
}
