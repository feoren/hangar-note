// Every dictionary at once, for the tests that compare the languages. The app never imports this
// file: a window loads only its own language (i18n.ts, `loadDictionary`), and i18n.test.ts checks
// that no app module imports it.

import de from "../i18n/de.json";
import el from "../i18n/el.json";
import en from "../i18n/en.json";
import es from "../i18n/es.json";
import fr from "../i18n/fr.json";
import it from "../i18n/it.json";
import ja from "../i18n/ja.json";
import pl from "../i18n/pl.json";
import pt from "../i18n/pt.json";
import ru from "../i18n/ru.json";
import tr from "../i18n/tr.json";
import zh from "../i18n/zh.json";
import type { Dictionary, Language } from "./i18n";

export const DICTIONARIES: Readonly<Record<Language, Dictionary>> = {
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
