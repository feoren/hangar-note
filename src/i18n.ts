// UI texts. The dictionaries live in `i18n/<language>.json` at the repository root, one flat
// object per language, so the Rust core (`crates/hangar-note-core/src/i18n.rs`, for the heading
// of a captured text) reads the same files. English defines the keys; every other dictionary is
// typed as `Record<MessageKey, string>`, so a missing key is a type error, and i18n.test.ts checks
// that no language has extra keys. Same twelve languages as Hangar. Placeholders: `{name}`, identical in
// all languages (checked by i18n.test.ts).
//
// Form of address: informal "you" wherever software in that language uses it (de "du", en, es,
// fr, el, it, pl, pt, ru, tr); Japanese and Chinese stay neutrally polite. Portuguese means
// Brazilian Portuguese (pt-BR), as in Hangar.

import { createContext, useContext } from "react";

import deTexts from "../i18n/de.json";
import elTexts from "../i18n/el.json";
import en from "../i18n/en.json";
import esTexts from "../i18n/es.json";
import frTexts from "../i18n/fr.json";
import itTexts from "../i18n/it.json";
import jaTexts from "../i18n/ja.json";
import plTexts from "../i18n/pl.json";
import ptTexts from "../i18n/pt.json";
import ruTexts from "../i18n/ru.json";
import trTexts from "../i18n/tr.json";
import zhTexts from "../i18n/zh.json";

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

const de: Record<MessageKey, string> = deTexts;
const el: Record<MessageKey, string> = elTexts;
const es: Record<MessageKey, string> = esTexts;
const fr: Record<MessageKey, string> = frTexts;
const it: Record<MessageKey, string> = itTexts;
const ja: Record<MessageKey, string> = jaTexts;
const pl: Record<MessageKey, string> = plTexts;
const pt: Record<MessageKey, string> = ptTexts;
const ru: Record<MessageKey, string> = ruTexts;
const tr: Record<MessageKey, string> = trTexts;
const zh: Record<MessageKey, string> = zhTexts;

export const DICTIONARIES: Record<Language, Record<MessageKey, string>> = {
  de,
  en,
  el,
  es,
  fr,
  it,
  ja,
  pl,
  pt,
  ru,
  tr,
  zh,
};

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

export function translate(language: Language, key: MessageKey, params?: Params): string {
  const text = DICTIONARIES[language][key];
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
