// A date and a time written in words in a line (ADR 0067): "morgen 14 Uhr Zahnarzt" becomes the
// task "- [ ] Zahnarzt @2026-12-26 14:00", in the format of due dates and reminders (ADR 0036,
// ADR 0046). Pure; the editor offers it with a hint and takes it only on Tab.
//
// The rule everywhere: rather nothing than something wrong.
// - No offer without a day that is understood; a time alone is never "today".
// - Nothing half is left at the cut: with a preposition, particle, number or time of day next to
//   the phrase, it is not offered. A preposition after it belongs to the words that follow ("mit
//   Anna"), except in Japanese, Chinese and Turkish.
// - The phrase is one day and at most one time, side by side, at the start or the end of the line.
// No past day, version number, price, amount, fixed name or street. The forms follow the language
// of the interface.

import { addDays, daysIn, isoOf, lineDue, localIso, nextWeekday, parseIso } from "./dueDates";
import type { Language } from "./i18n";
import { codeSpans } from "./links";

export interface PhraseTask {
  /** The line as a task with the date and time, the phrase taken out of its words. */
  line: string;
  date: string;
  time: string | null;
}

interface Lexicon {
  /** A word right before or after that changes the meaning: a time of day, "and", a name. */
  beside: string;
  /**
   * The language's prepositions, conjunctions and words of a time of day: one of them next to the
   * phrase would be left without its other half.
   */
  particles: string;
  /** Prepositions that, after the phrase, lead on to its words and take nothing from it. */
  trailing?: string;
  /** Words of a time of day, which would change what was read. */
  daytime?: string;
  /** "is", "was": the day in front is then the subject of a sentence. */
  copula?: string;
  /** Words before a lone number that mean a time and nothing else ("a las"). */
  clock?: string;
  /** After such a number, these make it a count, a half hour or a range. */
  counted?: string;
  /** Such a word up to three words away: weeks, months, "every", the past. */
  near: string;
  /** Words for today, tomorrow and the day after. */
  days: [string, string, string];
  /** Sunday first. */
  weekdays: [string, string, string, string, string, string, string];
  /** Words that may stand before a day and go with it ("am", "next", "by the"). */
  before?: string;
  /** "for": it goes with a weekday or a date, while "a cake for tomorrow" names no appointment. */
  for?: string;
  /** Words that may stand after a weekday and go with it ("prochain"). */
  after?: string;
  /** "in 3 days"; the number is its first group. */
  inDays: string;
  /** Before these, a day is past or comes again and again: no offer. */
  notBefore?: string;
  notAfter?: string;
  /** Short weekdays, Sunday first: a day only beside a date or a clear time. */
  short?: string[];
  /** A short weekday is also a word of the language ("so", "sat"): it needs its capital. */
  capital?: boolean;
  /** Short month names, January first, written with their dot. */
  shortMonths?: string[];
  /** Month names, January first, each an alternation. */
  months?: string[];
  /** Word between day and month, and between month and year ("de"). */
  of?: string;
  /** Month before the day too ("December 25"). */
  monthFirst?: boolean;
  /** Words before a time ("um", "at"). */
  at: string;
  /** Unit after an hour that makes it a time ("Uhr", "h"). */
  unit?: string;
  /** "am" and "pm" forms. */
  am?: string;
  pm?: string;
}

const LEXICONS: Record<Exclude<Language, "ja" | "zh">, Lexicon> = {
  de: {
    beside: "abends?|früh|morgens|mittags?|nachmittags?|vormittags?|nachts?|und|oder|zwischen",
    particles:
      "an|am|auf|aus|bei|beim|bis|durch|für|gegen|in|im|ins|mit|nach|ohne|seit|um|unter|über|von|vom|vor|zu|zum|zur|zwischen|ab|als|wie|und|oder|aber|pro|je|erst|spätestens|frühestens|ca|circa|früh|abend|morgens|mittag|nachmittag|vormittag|nacht|uhr",
    trailing: "mit|bei|beim|in|im|ins|zu|zum|zur|für|nach|auf|an|am|ohne|von|vom|über|vor",
    daytime: "abends?|früh|morgens|morgen|mittags?|nachmittags?|vormittags?|nachts?",
    copula: "ist|war|sind|waren|wird|werden",
    short: ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"],
    capital: true,
    shortMonths: [
      "jan",
      "feb",
      "mär|mrz",
      "apr",
      "",
      "jun",
      "jul",
      "aug",
      "sept|sep",
      "okt",
      "nov",
      "dez",
    ],
    near: "wochen?|monate?n?|jahre?n?|übernächste[nrsm]?|jede[nrsm]?|war(?:en)?|gewesen|letzte[nrsm]?|vergangene[nrsm]?|tage|tagen",
    days: ["heute", "morgen", "übermorgen"],
    weekdays: [
      "sonntag",
      "montag",
      "dienstag",
      "mittwoch",
      "donnerstag",
      "freitag",
      "samstag|sonnabend",
    ],
    before: "am|bis|ab|nächsten|nächste|nächster|kommenden|diesen",
    inDays: "in (\\d{1,3}) tag(?:en)?",
    notBefore: "letzten|letzte|letzter|vergangenen|jeden|jede|seit|vor|guten|der|den|heute|gestern",
    months: [
      "januar|jänner",
      "februar",
      "märz",
      "april",
      "mai",
      "juni",
      "juli",
      "august",
      "september",
      "oktober",
      "november",
      "dezember",
    ],
    at: "um|ab|bis|gegen",
    unit: "uhr",
  },
  en: {
    beside: "morning|afternoon|evening|night|noon|and|or|between|after|black|good|cyber",
    particles:
      "at|by|from|to|of|for|in|on|until|till|before|after|since|with|without|about|around|and|or|than|as|morning|afternoon|evening|night|noon|midnight|am|pm|o'clock",
    trailing: "with|for|in|on|at|of|about|without|after|before|from",
    daytime: "morning|afternoon|evening|night|noon|midnight|am|pm",
    copula: "is|was|are|were|will",
    clock: "at",
    counted:
      "percent|people|persons|guys|dollars|euros|pounds|usd|eur|gbp|km|kg|miles|years|minutes|mins?|hours|hrs|days|weeks|months|times|pm|am|to|till|until|or|and|of|thirty|fifteen|forty|o'clock|sharp|ish",
    short: ["sun", "mon", "tues|tue", "wed", "thurs|thur|thu", "fri", "sat"],
    capital: true,
    near: "weeks?|months?|years?|every|last|was|were|days",
    days: ["today", "tomorrow", "the day after tomorrow|day after tomorrow"],
    weekdays: ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"],
    before: "on|by|until|next|this|coming",
    inDays: "in (\\d{1,3}) days?",
    notBefore: "last|every|since|previous|past",
    months: [
      "january|jan",
      "february|feb",
      "march|mar",
      "april|apr",
      "may",
      "june|jun",
      "july|jul",
      "august|aug",
      "september|sept|sep",
      "october|oct",
      "november|nov",
      "december|dec",
    ],
    of: "of",
    monthFirst: true,
    at: "at|by|from",
    am: "a\\.?m\\.?",
    pm: "p\\.?m\\.?",
  },
  es: {
    beside: "por|tarde|noche|y|o|entre|santo|santa",
    particles:
      "a|al|de|del|desde|hasta|para|por|en|con|sin|sobre|entre|hacia|tras|antes|después|y|o|que|el|mañana|tarde|noche|mediodía",
    trailing: "con|para|en|a|al|de|del|sin|sobre",
    daytime: "mañana|tarde|noche|mediodía|día",
    copula: "es|fue|está|son",
    clock: "a las|a la|sobre las",
    counted: "euros|personas|años|km|kg|minutos|horas|días|y|o|a|hasta|de|del|por|menos|en punto",
    short: ["dom", "lun", "mar", "mié|mie", "jue", "vie", "sáb|sab"],
    shortMonths: [
      "ene",
      "feb",
      "mar",
      "abr",
      "may",
      "jun",
      "jul",
      "ago",
      "sept|sep",
      "oct",
      "nov",
      "dic",
    ],
    near: "semanas?|mes(?:es)?|años?|cada|fue|era|pasad[oa]|días",
    days: ["hoy", "mañana", "pasado mañana"],
    weekdays: ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
    before: "el|este|el próximo|próximo|para el|antes del",
    after: "que viene|próximo",
    inDays: "(?:en|dentro de) (\\d{1,3}) días?",
    notBefore: "la|esta|por|de|cada|buena|pasado|los|todos los",
    notAfter: "pasado",
    months: [
      "enero",
      "febrero",
      "marzo",
      "abril",
      "mayo",
      "junio",
      "julio",
      "agosto",
      "septiembre|setiembre",
      "octubre",
      "noviembre",
      "diciembre",
    ],
    of: "de",
    at: "a las|a la|sobre las",
    unit: "h",
    am: "a\\. ?m\\.",
    pm: "p\\. ?m\\.",
  },
  fr: {
    beside: "matin|soir|après-midi|nuit|midi|et|ou|entre|saint|gras",
    particles:
      "à|a|de|du|des|au|aux|pour|par|en|dans|sur|sous|avec|sans|vers|chez|depuis|jusque|jusqu'à|jusqu'au|jusqu’à|jusqu’au|avant|après|entre|et|ou|que|matin|soir|midi|après-midi|nuit",
    trailing: "à|a|de|du|des|au|aux|chez|avec|sans|pour|en|dans|sur",
    daytime: "matin|soir|après-midi|nuit|midi",
    copula: "est|sera|était",
    short: ["dim", "lun", "mar", "mer", "jeu", "ven", "sam"],
    shortMonths: ["janv", "févr|fév", "", "avr", "", "", "juil", "", "sept", "oct", "nov", "déc"],
    near: "semaines?|mois|années?|chaque|était|dernière?|jours|huit|quinze",
    days: ["aujourd'hui|aujourd’hui", "demain", "après-demain"],
    weekdays: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
    before: "le|ce|avant le|d'ici|avant",
    for: "pour le|pour",
    after: "prochain",
    inDays: "dans (\\d{1,3}) jours?",
    notBefore: "chaque|tous les|depuis|dernier",
    notAfter: "dernier|passé",
    months: [
      "janvier",
      "février",
      "mars",
      "avril",
      "mai",
      "juin",
      "juillet",
      "août",
      "septembre",
      "octobre",
      "novembre",
      "décembre",
    ],
    at: "à|vers",
    unit: "h|heures?",
  },
  it: {
    beside: "mattina|sera|pomeriggio|notte|e|o|tra|fra|santo|santa",
    particles:
      "a|ad|al|alle|allo|alla|di|del|dello|della|da|dal|dalla|dallo|in|nel|nella|con|su|per|tra|fra|entro|fino|prima|dopo|e|ed|o|che|mattina|sera|pomeriggio|notte|mezzogiorno",
    trailing: "con|per|a|ad|al|alla|allo|di|del|dello|della|da|dal|dalla|in|nel|nella|su",
    daytime: "mattina|sera|pomeriggio|notte|mezzogiorno",
    copula: "è|sarà|era",
    clock: "alle ore|alle|ore",
    counted: "euro|persone|anni|km|kg|minuti|ore|giorni|e|o|a|fino|di|del|meno|in punto",
    short: ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
    shortMonths: [
      "gen",
      "feb",
      "mar",
      "apr",
      "mag",
      "giu",
      "lug",
      "ago",
      "set",
      "ott",
      "nov",
      "dic",
    ],
    near: "settimane?|mes[ei]|anni?o?|ogni|era|scors[oa]|giorni",
    days: ["oggi", "domani", "dopodomani"],
    weekdays: ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"],
    before: "il|questo|entro|entro il|prossimo",
    after: "prossimo|prossima",
    inDays: "(?:tra|fra) (\\d{1,3}) giorn[oi]",
    notBefore: "ogni|scorso|scorsa|dallo|da",
    notAfter: "scorso|scorsa",
    months: [
      "gennaio",
      "febbraio",
      "marzo",
      "aprile",
      "maggio",
      "giugno",
      "luglio",
      "agosto",
      "settembre",
      "ottobre",
      "novembre",
      "dicembre",
    ],
    at: "alle ore|alle|ore",
  },
  pt: {
    beside: "manhã|tarde|noite|e|ou|entre|santo|santa",
    particles:
      "a|à|às|ao|aos|as|de|do|da|dos|das|em|no|na|nos|nas|por|para|pra|com|sem|sobre|entre|até|desde|antes|depois|e|ou|que|manhã|tarde|noite|meio-dia|cedo",
    trailing: "com|para|pra|em|no|na|a|à|ao|de|do|da|sem|sobre|por",
    daytime: "manhã|tarde|noite|meio-dia|dia",
    copula: "é|foi|será",
    clock: "às",
    counted: "euros|reais|pessoas|anos|km|kg|minutos|horas|dias|e|ou|a|até|de|da|do|menos|em ponto",
    short: ["dom", "seg", "ter", "qua", "qui", "sex", "sáb|sab"],
    shortMonths: [
      "jan",
      "fev",
      "mar",
      "abr",
      "mai",
      "jun",
      "jul",
      "ago",
      "set",
      "out",
      "nov",
      "dez",
    ],
    near: "semanas?|mês|meses|anos?|cada|foi|era|dias",
    days: ["hoje", "amanhã", "depois de amanhã"],
    weekdays: [
      "domingo",
      "segunda-feira|segunda feira|segunda",
      "terça-feira|terça feira|terça",
      "quarta-feira|quarta feira|quarta",
      "quinta-feira|quinta feira|quinta",
      "sexta-feira|sexta feira|sexta",
      "sábado",
    ],
    before: "na|no|em|até|até a|até o|esta|este|próxima|próximo|na próxima|no próximo",
    after: "que vem",
    inDays: "(?:em|daqui a) (\\d{1,3}) dias?",
    notBefore: "cada|toda|todo|desde|última|último|passada|passado",
    notAfter: "passada|passado",
    months: [
      "janeiro",
      "fevereiro",
      "março",
      "abril",
      "maio",
      "junho",
      "julho",
      "agosto",
      "setembro",
      "outubro",
      "novembro",
      "dezembro",
    ],
    of: "de",
    at: "às|as|ao",
    unit: "h|horas?",
  },
  pl: {
    beside: "rano|wieczorem|wieczór|popołudniu|i|lub|albo|między|wielki|wielka|wielkiego|tłusty",
    particles:
      "w|we|o|z|ze|na|do|od|po|za|przed|przy|u|dla|bez|nad|pod|między|i|lub|albo|a|że|rano|wieczorem|wieczór|popołudniu|południe|nocy|godzinie",
    trailing: "z|ze|w|we|na|u|dla|bez|po|o",
    daytime: "rano|wieczorem|wieczór|popołudniu|południe|nocy",
    copula: "jest|był|była|to|będzie",
    clock: "o godzinie|o godz\\.|o godz",
    short: ["niedz|ndz|nd", "pon|pn", "wt", "śr", "czw", "pt", "sob"],
    shortMonths: [
      "sty",
      "lut",
      "mar",
      "kwi",
      "maj",
      "cze",
      "lip",
      "sie",
      "wrz",
      "paź",
      "lis",
      "gru",
    ],
    near: "tydzień|tygodni(?:e|a|u)?|miesiąc|każd[yąa]|był[ao]?|dni",
    days: ["dzisiaj|dziś", "jutro", "pojutrze"],
    weekdays: [
      "niedziela|niedzielę",
      "poniedziałek",
      "wtorek",
      "środa|środę",
      "czwartek",
      "piątek",
      "sobota|sobotę",
    ],
    before: "w|we|do|w najbliższy|w przyszły|w przyszłą|przyszły",
    for: "na",
    inDays: "za (\\d{1,3}) (?:dni|dzień)",
    notBefore: "każdy|każdą|co|od|zeszły|zeszłą|ostatni|ostatnią",
    months: [
      "stycznia",
      "lutego",
      "marca",
      "kwietnia",
      "maja",
      "czerwca",
      "lipca",
      "sierpnia",
      "września",
      "października",
      "listopada",
      "grudnia",
    ],
    at: "o godzinie|o godz\\.|o godz|o",
  },
  ru: {
    beside:
      "утром|вечером|днём|днем|ночью|вечера|утра|и|или|между|страстная|чёрная|черная|великая|чистый",
    particles:
      "в|во|на|к|ко|с|со|до|от|из|за|по|под|над|о|об|у|для|без|при|про|через|перед|после|между|и|или|а|что|утром|вечером|днём|днем|ночью|утра|вечера|дня|ночи",
    trailing: "с|со|в|во|на|к|у|для|без|по|о|об",
    daytime: "утром|вечером|днём|днем|ночью|утра|вечера|дня|ночи",
    copula: "был|была|будет|это",
    short: ["вс", "пн", "вт", "ср", "чт", "пт", "сб"],
    shortMonths: [
      "янв",
      "фев|февр",
      "мар",
      "апр",
      "",
      "июн",
      "июл",
      "авг",
      "сен|сент",
      "окт",
      "ноя|нояб",
      "дек",
    ],
    near: "недел[юяиье]|месяц(?:а|ев)?|кажд(?:ый|ую|ое)|был[ао]?|дней|дня",
    days: ["сегодня", "завтра", "послезавтра"],
    weekdays: [
      "воскресенье",
      "понедельник",
      "вторник",
      "среда|среду",
      "четверг",
      "пятница|пятницу",
      "суббота|субботу",
    ],
    before: "в|во|до|к|в следующий|в следующую|в ближайший|в ближайшую",
    for: "на",
    inDays: "через (\\d{1,3}) (?:дня|дней|день)",
    notBefore: "каждый|каждую|каждое|с|прошлый|прошлую|прошлое",
    months: [
      "января",
      "февраля",
      "марта",
      "апреля",
      "мая",
      "июня",
      "июля",
      "августа",
      "сентября",
      "октября",
      "ноября",
      "декабря",
    ],
    at: "в",
    unit: "часов|часа|час|ч\\.",
  },
  tr: {
    beside: "sabah|akşam|öğlen|öğleden|gece|ve|veya|kara",
    particles:
      "için|kadar|önce|sonra|beri|itibaren|gibi|ile|ve|veya|göre|doğru|sabah|sabahı|akşam|akşamı|öğlen|öğle|öğleden|gece|gecesi|saat",
    clock: "saat",
    counted:
      "lira|tl|kişi|yaş|km|kg|dakika|saat|gün|ve|veya|ile|buçuk\\p{L}*|çeyrek|arası|sularında|civarı|civarında",
    short: ["paz", "pzt", "sal", "çar", "per", "cum", "cmt"],
    capital: true,
    shortMonths: [
      "oca",
      "şub",
      "mar",
      "nis",
      "may",
      "haz",
      "tem",
      "ağu",
      "eyl",
      "eki",
      "kas",
      "ara",
    ],
    near: "hafta|haftaya|haftası|ay|her|geçen",
    days: ["bugün", "yarın", "öbür gün|yarından sonra"],
    weekdays: ["pazar", "pazartesi", "salı", "çarşamba", "perşembe", "cuma", "cumartesi"],
    before: "bu|gelecek|önümüzdeki",
    after: "günü",
    inDays: "(\\d{1,3}) gün sonra",
    notBefore: "her|geçen",
    months: [
      "ocak",
      "şubat",
      "mart",
      "nisan",
      "mayıs",
      "haziran",
      "temmuz",
      "ağustos",
      "eylül",
      "ekim",
      "kasım",
      "aralık",
    ],
    at: "saat",
  },
  el: {
    beside: "πρωί|βράδυ|απόγευμα|μεσημέρι|και|ή|μεγάλη|μεγάλο",
    particles:
      "σε|στο|στη|στην|στις|στον|από|για|με|χωρίς|προς|ως|έως|μέχρι|πριν|μετά|κατά|και|ή|πρωί|βράδυ|απόγευμα|μεσημέρι|νύχτα",
    trailing: "με|σε|στο|στη|στην|στον|στις|για|χωρίς|προς",
    daytime: "πρωί|βράδυ|απόγευμα|μεσημέρι|νύχτα",
    copula: "είναι|ήταν|θα",
    clock: "στις|στη",
    counted: "ευρώ|άτομα|χρόνια|χλμ|κιλά|λεπτά|ώρες|ημέρες|και|ή|έως|παρά",
    short: ["κυρ", "δευ", "τρί|τρι", "τετ", "πέμ|πεμ", "παρ", "σάβ|σαβ"],
    capital: true,
    shortMonths: [
      "ιαν",
      "φεβ",
      "μαρ",
      "απρ",
      "μαϊ",
      "ιουν",
      "ιουλ",
      "αυγ",
      "σεπ",
      "οκτ",
      "νοε",
      "δεκ",
    ],
    near: "εβδομάδα|εβδομάδες|μήνα|κάθε|ήταν|ημέρες|μέρες",
    days: ["σήμερα", "αύριο", "μεθαύριο"],
    weekdays: ["κυριακή", "δευτέρα", "τρίτη", "τετάρτη", "πέμπτη", "παρασκευή", "σάββατο"],
    before:
      "μέχρι την|μέχρι τη|μέχρι το|μέχρι|έως την|έως|την|το|τη|στην|στο|ως την|μέχρι την|την επόμενη|την ερχόμενη|το επόμενο",
    inDays: "σε (\\d{1,3}) (?:ημέρες|μέρες|ημέρα|μέρα)",
    notBefore: "κάθε|από|περασμένη|περασμένο",
    months: [
      "ιανουαρίου",
      "φεβρουαρίου",
      "μαρτίου",
      "απριλίου",
      "μαΐου",
      "ιουνίου",
      "ιουλίου",
      "αυγούστου",
      "σεπτεμβρίου",
      "οκτωβρίου",
      "νοεμβρίου",
      "δεκεμβρίου",
    ],
    at: "στις|στη",
    am: "π\\.μ\\.",
    pm: "μ\\.μ\\.",
  },
};

/** A day as found: a calendar day with or without its year, or one counted from today. */
type Day =
  | { days: number }
  // `bare`: the weekday alone, with no word of its own.
  | { weekday: number; nextWeek?: boolean; bare?: boolean }
  | { year: number | null; month: number; day: number };
/**
 * `weak`: a lone number after "um", counting only at the end of the line, or anywhere when it is
 * `strong` ("a las 9") and stands right after the day. `attached`: "14h" without
 * a word of a clock, as often a duration: it counts only right after the day.
 */
type Time = { hour: number; minute: number; weak?: boolean; strong?: boolean; attached?: boolean };
interface Found<T> {
  from: number;
  to: number;
  value: T;
}

/** What may follow the day's number before its month. */
const SUFFIX: Partial<Record<Language, string>> = {
  de: "\\.?",
  en: "(?:st|nd|rd|th)?",
  fr: "(?:er)?",
  it: "[°º]?",
};

/** A word's edges in alphabetic text: nothing glued on either side. */
const START = "(?<=^|\\s)";
const END = "(?=$|[\\s,;!?]|[.:](?![\\p{L}\\p{N}]))";

function find<T>(
  text: string,
  source: string,
  value: (match: RegExpExecArray) => T | null,
): Found<T>[] {
  const found: Found<T>[] = [];
  for (const match of text.matchAll(new RegExp(source, "giu"))) {
    const read = value(match);
    if (read !== null)
      found.push({ from: match.index, to: match.index + match[0].length, value: read });
  }
  return found;
}

const number = (text: string | undefined) => Number(text ?? "0");

function alphabetic(text: string, language: Exclude<Language, "ja" | "zh">) {
  const words = LEXICONS[language];
  const lead = [words.for, words.before].filter((each) => each !== undefined).join("|");
  // Up to two: "by next Friday".
  const before = lead === "" ? "" : `(?:(?:${lead}) ){0,2}`;
  const beforeToday = words.before === undefined ? "" : `(?:(?:${words.before}) ){0,2}`;
  const after = words.after === undefined ? "" : `(?: (?:${words.after}))?`;
  const days: Found<Day>[] = [];
  const word = (body: string, value: (match: RegExpExecArray) => Day | null) => {
    days.push(...find(text, `${START}${body}${END}`, value));
  };
  words.days.forEach((each, days_) => {
    word(`${beforeToday}(${each})`, (match) =>
      // German "Morgen" inside a sentence is the morning.
      language === "de" && match[1] === "Morgen" && match.index > 0 ? null : { days: days_ },
    );
  });
  words.weekdays.forEach((each, weekday) => {
    // "sexta edição", "τρίτη φορά", "среда": also ordinals and common words.
    const ambiguous =
      (language === "pt" && weekday >= 1 && weekday <= 5) ||
      (language === "el" && weekday >= 1 && weekday <= 4) ||
      (language === "ru" && weekday === 3) ||
      // "pazar" is also the market.
      (language === "tr" && weekday === 0);
    word(`(?<pre>${before})(?<name>${each})${after}`, (match) =>
      // "na segunda parte": an ordinal, not a day.
      (language === "pt" &&
        ambiguous &&
        /^ (?:parte|vez|edição|temporada|fase|metade)(?!\p{L})/iu.test(
          text.slice(match.index + match[0].length),
        )) ||
      (ambiguous &&
        match.groups?.["pre"] === "" &&
        !match.groups["name"]?.includes("-") &&
        !match[0].endsWith(" günü"))
        ? null
        : {
            weekday,
            bare: match.groups?.["pre"] === "" && match[0].length === match.groups["name"]?.length,
          },
    );
  });
  if (language === "tr") {
    // "rapor cumaya kadar": due by then; only at the end, "cumaya kadar kapalı" says how long.
    const due = [
      "yarına",
      "pazartesiye",
      "salıya",
      "çarşambaya",
      "perşembeye",
      "cumaya",
      "cumartesiye",
    ];
    word(`(?<name>${due.join("|")}) kadar(?=[\\s.!?]*$)`, (match) => {
      const at = due.indexOf(match.groups?.["name"]?.toLowerCase() ?? "");
      return at === 0 ? { days: 1 } : { weekday: at === 6 ? 6 : at };
    });
  }
  word(words.inDays, (match) => {
    const count = number(match[1]);
    return count >= 1 && count <= 365 ? { days: count } : null;
  });
  word(`${before}(\\d{4})-(\\d{2})-(\\d{2})`, (match) => ({
    year: number(match[1]),
    month: number(match[2]),
    day: number(match[3]),
  }));
  const year = "(\\d{4})";
  words.months?.forEach((each, at) => {
    const month = at + 1;
    const of = words.of === undefined ? "" : `(?:${words.of} )?`;
    const suffix = SUFFIX[language] ?? "";
    const short = words.shortMonths?.[at] ?? "";
    // "11. Jan.", "11 janv.": short only with its dot, which belongs to it.
    const name = short === "" ? `(?:${each})` : `(?:(?:${short})\\.|${each})`;
    word(`${before}(\\d{1,2})${suffix} ${of}${name}(?: ${of}${year})?`, (match) =>
      // "5 may be long": where the month is also a verb, only at the end without a year.
      language === "en" &&
      (month === 3 || month === 5) &&
      match[2] === undefined &&
      /\p{L}/u.test(text.slice(match.index + match[0].length))
        ? null
        : {
            year: match[2] === undefined ? null : number(match[2]),
            month,
            day: number(match[1]),
          },
    );
    if (words.monthFirst === true) {
      word(`${before}(?<name>${each})\\.? (\\d{1,2})(?:st|nd|rd|th)?(?:,? ${year})?`, (match) => {
        const rest = text.slice(match.index + match[0].length);
        // "may 12 people", "march 10 miles": without a year at the end of the line, before a time,
        // or written as a date at its start ("May 5 dentist").
        const dated =
          match[3] !== undefined ||
          !/\p{L}/u.test(rest) ||
          /^\s*(?:at \d|\d{1,2}(?::\d\d)? ?[ap]\.?m)/iu.test(rest) ||
          (match.index === 0 && /^\p{Lu}/u.test(match[0]) && !counts(rest, words));
        return dated
          ? {
              year: match[3] === undefined ? null : number(match[3]),
              month,
              day: number(match[2]),
            }
          : null;
      });
    }
  });
  if (
    language === "de" ||
    language === "pl" ||
    language === "ru" ||
    language === "tr" ||
    language === "el"
  ) {
    word(`${before}(\\d{1,2})\\.(\\d{1,2})\\.${year}`, (match) => ({
      year: number(match[3]),
      month: number(match[2]),
      day: number(match[1]),
    }));
    // Without a year, "3.1." is as often a chapter: it needs two digits or a word before it.
    days.push(
      ...find(
        text,
        `${START}(?<pre>(?:${words.before ?? "am"}) )?(?<d>\\d{1,2})\\.(?<m>\\d{1,2})(?<dot>\\.)?(?=$|[\\s,;!?)])`,
        (match): Day | null => {
          const { pre, d = "", m = "", dot } = match.groups ?? {};
          if (language === "de") {
            if (dot === undefined) return null;
            // "Montag, 3.1.": the weekday says it is a date.
            const named = weekdayBefore(words).test(text.slice(0, match.index));
            if (pre === undefined && d.length < 2 && m.length < 2 && !named) return null;
          } else if (
            // "w 2.5 godziny", "2.5 kg": two digits for the month, and nothing after it.
            m.length < 2 ||
            /[\p{L}\p{N}]/u.test(text.slice(match.index + match[0].length))
          ) {
            return null;
          }
          return { year: null, month: number(m), day: number(d) };
        },
      ),
    );
  }
  if (
    language === "es" ||
    language === "fr" ||
    language === "it" ||
    language === "pt" ||
    language === "el"
  ) {
    days.push(
      ...find(
        text,
        `${START}(?<pre>(?:${words.before ?? ""}|dia) )?(?<d>\\d{1,2})/(?<m>\\d{1,2})(?:/(?<y>\\d{4}))?${END}`,
        (match): Day | null => {
          const { pre, d, m = "", y } = match.groups ?? {};
          // "el 1/2 taza": without a year as for the dots.
          const rest = text.slice(match.index + match[0].length);
          if (y === undefined && (pre === undefined || m.length < 2 || /[\p{L}\p{N}]/u.test(rest)))
            return null;
          return { year: y === undefined ? null : number(y), month: number(m), day: number(d) };
        },
      ),
    );
  }
  if (language === "en") {
    // Month or day first: only where the numbers leave one reading.
    word(`${before}(\\d{1,2})/(\\d{1,2})/${year}`, (match) => {
      const [a, b] = [number(match[1]), number(match[2])];
      if (a <= 12 && b <= 12 && a !== b) return null;
      return a > 12
        ? { year: number(match[3]), month: b, day: a }
        : { year: number(match[3]), month: a, day: b };
    });
  }

  const times: Found<Time>[] = [];
  const at = `(?<at>(?:${words.at}) )?`;
  const unit = words.unit === undefined ? "" : `(?<unit> ?(?:${words.unit}))?`;
  const half = words.am === undefined ? "" : `(?: ?(?<half>(?<am>${words.am})|${words.pm ?? ""}))?`;
  times.push(
    ...find(
      text,
      `${START}${at}(?<h>\\d{1,2})(?:(?<sep>[:.]|h)(?<min>\\d{2}))?${unit}(?<tail> \\d{2}(?![\\p{L}\\p{N}]))?${half}(?:['’](?:te|de|ta|da))?${END}`,
      (match): Time | null => {
        const {
          at: lead,
          h = "",
          sep,
          min,
          unit: told,
          half: meridiem,
          am,
          tail,
        } = match.groups ?? {};
        let hour = number(h);
        const minute = number(min ?? (told === undefined ? undefined : tail?.trim()));
        if (tail !== undefined && (told === undefined || min !== undefined)) return null;
        if (sep === "." && told === undefined) return null;
        if (sep === "h" && !/^(fr|pt|es|it)$/.test(language)) return null;
        if (hour > 23 || minute > 59) return null;
        if (meridiem !== undefined) {
          if (hour < 1 || hour > 12) return null;
          hour = (hour % 12) + (am === undefined ? 12 : 0);
          return { hour, minute };
        }
        // "20 heures", "8 часов" alone are as often how long something takes.
        if (told !== undefined && lead === undefined && /^(es|fr|pt|ru)$/.test(language)) {
          if (sep !== "h") return told.trim() === "h" ? { hour, minute, attached: true } : null;
        }
        if (told !== undefined || sep === "h" || sep === ":") return { hour, minute };
        // A lone number counts after "um", on a 24 hour clock.
        const strong =
          words.clock !== undefined && new RegExp(`^(?:${words.clock}) $`, "iu").test(lead ?? "");
        if (lead === undefined || hour < 7 || (language === "en" && !strong)) return null;
        return { hour, minute: 0, weak: true, strong };
      },
    ),
  );
  return { days, times };
}

const CJK_DAYS: Record<"ja" | "zh", [string, number][]> = {
  ja: [
    ["明後日|あさって", 2],
    ["明日(?![香子美菜花])", 1],
    ["今日(?![はも]?中)|本日", 0],
  ],
  zh: [
    ["大后天|大後天", 3],
    ["后天|後天", 2],
    ["明天", 1],
    ["今天", 0],
  ],
};

function cjk(text: string, language: "ja" | "zh") {
  const days: Found<Day>[] = [];
  // A "まで" or "之前" sets a deadline and goes with the day. A "まで" that words follow says how
  // long, so it stays, and nothing is offered.
  const after =
    language === "ja"
      ? "(?:までに|まで(?=[\\s。.!！]*$)|に)?"
      : "(?:(?:之前|以前)(?![不没沒别別]))?";
  for (const [words, count] of CJK_DAYS[language]) {
    days.push(...find(text, `(?<![毎每昨大])(?:${words})${after}`, () => ({ days: count })));
  }
  const names = "日一二三四五六";
  const weekday =
    language === "ja"
      ? `(?<week>来週の?|今週の?|次の)?(?<name>[日月火水木金土])曜日?${after}`
      : "(?<week>下个?|下個?|这个?|這個?|本)?(?:周|週|星期|礼拜|禮拜)(?<name>[日天一二三四五六])(?:(?:之前|以前)(?![不没沒别別]))?";
  days.push(
    ...find(text, weekday, (match): Day | null => {
      const head = text.slice(0, match.index);
      // Every, last, the week after next, "一周五次": not one day that lies ahead.
      if (/(?:[毎每上先昨再下个個一二三四五六七八九十两兩几幾\d]|週の?)$/u.test(head)) return null;
      const { week = "", name = "" } = match.groups ?? {};
      const day = name === "天" ? "日" : name;
      return {
        weekday: language === "ja" ? "日月火水木金土".indexOf(day) : names.indexOf(day),
        nextWeek: /^(?:来週|下)/u.test(week),
      };
    }),
  );
  const inDays = language === "ja" ? `(\\d{1,3})日後${after}` : "(\\d{1,3})天(?:后|後|以后|以後)";
  days.push(
    ...find(text, inDays, (match): Day | null => {
      const count = number(match[1]);
      return count >= 1 && count <= 365 ? { days: count } : null;
    }),
    ...find(
      text,
      `(?:(\\d{4})年)?(?<![\\d年])(\\d{1,2})月(\\d{1,2})[日号號]${after}`,
      (match): Day => ({
        year: match[1] === undefined ? null : number(match[1]),
        month: number(match[2]),
        day: number(match[3]),
      }),
    ),
    ...find(
      text,
      `(?<![\\d./-])(\\d{4})[-/](\\d{1,2})[-/](\\d{1,2})(?![\\d./-])`,
      (match): Day => ({
        year: number(match[1]),
        month: number(match[2]),
        day: number(match[3]),
      }),
    ),
  );
  const half = language === "ja" ? "午前|午後" : "凌晨|早上|上午|中午|下午|晚上";
  const hour = language === "ja" ? "時(?!間)" : "[点點时時](?![间間])";
  const tail = language === "ja" ? "(?:から|に)?" : "";
  const times = find(
    text,
    `(${half})?(?<![\\d.:])(\\d{1,2})(?:${hour}(?:(\\d{1,2})分|(半))?|[:：](\\d{2}))${tail}`,
    (match): Time | null => {
      let h = number(match[2]);
      const minute = match[4] !== undefined ? 30 : number(match[3] ?? match[5]);
      const part = match[1];
      if (h > 23 || minute > 59) return null;
      // Twelve at night: noon to one reader, midnight to another.
      if (h === 12 && part !== undefined && /晚上|凌晨/u.test(part)) return null;
      if (part !== undefined && /午後|下午|晚上/u.test(part) && h < 12) h += 12;
      return { hour: h, minute };
    },
  );
  return { days, times };
}

/** The short and the full weekdays of a lexicon. */
const weekdayNames = (words: Lexicon) =>
  words.weekdays.map((full, at) => `${full}|(?:${words.short?.[at] ?? full})\\.?`);

/** A weekday that stands right before. */
function weekdayBefore(words: Lexicon): RegExp {
  return new RegExp(`(?:^|\\s)(?:${weekdayNames(words).join("|")}),?\\s*$`, "iu");
}

/** A weekday as written, `short` in its short form, `lower` without the capital that one needs. */
interface Weekday {
  weekday: number;
  short: boolean;
  lower: boolean;
}

const full = (weekday: number): Weekday => ({ weekday, short: false, lower: false });

/** Every way a weekday is written, to be read beside a date or a time. */
function weekdayTokens(text: string, language: Language): Found<Weekday>[] {
  if (language === "ja") {
    return [
      ...find(text, "[（(]([日月火水木金土])(?:曜日?)?[)）]", (match) =>
        full("日月火水木金土".indexOf(match[1] ?? "")),
      ),
      ...find(text, "([日月火水木金土])曜日?", (match) =>
        full("日月火水木金土".indexOf(match[1] ?? "")),
      ),
    ];
  }
  if (language === "zh") {
    return find(text, "[（(]?(?:周|週|星期|礼拜|禮拜)([日天一二三四五六])[)）]?", (match) => {
      const name = match[1] === "天" ? "日" : (match[1] ?? "");
      return full("日一二三四五六".indexOf(name));
    });
  }
  const words = LEXICONS[language];
  const lead = words.before === undefined ? "" : `(?:(?:${words.before}) ){0,2}`;
  return weekdayNames(words).flatMap((names, weekday) =>
    find(text, `(?<=^|\\s|\\()\\(?${lead}(?<name>${names})(?=$|[\\s,;!?).])\\)?`, (match) => {
      const name = match.groups?.["name"] ?? "";
      const short =
        name.replace(/\.$/, "").length <= 5 &&
        !new RegExp(`^(?:${words.weekdays[weekday] ?? ""})$`, "iu").test(name);
      const lower = short && words.capital === true && !/^\p{Lu}/u.test(name);
      return { weekday, short, lower };
    }),
  );
}

/** What may stand between a weekday and its date: "Montag, den", "1月11日 (". */
const BEFORE_DATE = /^\s*[,、，]?\s*(?:(?:den|the|le|el|il)\s+)?$/iu;
const AFTER_DATE = /^\s*[,、，]?\s*$/u;

/**
 * The days with their weekdays: one beside a date is part of it (`null` when the two name
 * different days), a short or ambiguous one beside a clear time is a day of its own.
 */
function withWeekdays(
  text: string,
  days: Found<Day>[],
  times: Found<Time>[],
  tokens: Found<Weekday>[],
  today: string,
): Found<Day>[] | null {
  let out = days;
  for (const date of days) {
    if (!("month" in date.value)) continue;
    const beside = tokens.find(
      (token) =>
        (token.to <= date.from && BEFORE_DATE.test(text.slice(token.to, date.from))) ||
        (token.from >= date.to && AFTER_DATE.test(text.slice(date.to, token.from))),
    );
    if (beside === undefined) continue;
    const iso = dayOf(date.value, today);
    if (iso === null || parseIso(iso) === null) return null;
    if (new Date(`${iso}T12:00:00Z`).getUTCDay() !== beside.value.weekday) return null;
    const from = Math.min(beside.from, date.from);
    const to = Math.max(beside.to, date.to);
    out = out.filter((day) => day.to <= from || day.from >= to);
    out.push({ from, to, value: date.value });
  }
  // Without a date, a word such as "so" or "sat" is a weekday only with its capital.
  for (const token of longest(tokens.filter((each) => !each.value.lower))) {
    const clear = times.some(
      (time) =>
        (time.value.weak !== true || time.value.strong === true) &&
        time.from >= token.to &&
        /^\s*[,、，]?\s*$/u.test(text.slice(token.to, time.from)),
    );
    if (clear && !out.some((day) => token.from < day.to && token.to > day.from)) {
      out.push({ from: token.from, to: token.to, value: { weekday: token.value.weekday } });
    }
  }
  return out;
}

/** What joins two weekdays of a list: "Mo + Mi", "lun y mié", "(月)(水)". */
const LISTED =
  /^(?:\s|[,+&/・、，]|(?<!\p{L})(?:u\.|und|and|y|e|et|i|и|ve|ile|και|和|と)(?!\p{L}))*$/iu;

/** Whether another weekday is listed before or after the phrase: then it names no one day. */
function listed(text: string, from: number, to: number, tokens: Found<Weekday>[]): boolean {
  const shortDay = tokens.some((each) => each.value.short && each.from < to && each.to > from);
  return tokens.some((each) => {
    if (each.from < to && each.to > from) return false;
    const gap = each.to <= from ? text.slice(each.to, from) : text.slice(to, each.from);
    // "Hotel del mar lunes": a short word only spaced from a full day is a word of the text.
    return LISTED.test(gap) && !(each.value.short && !shortDay && /^\s+$/u.test(gap));
  });
}

/** Matches inside longer ones are the same words read shorter. */
function longest<T>(found: Found<T>[]): Found<T>[] {
  const sorted = [...found].sort((a, b) => a.from - b.from || b.to - a.to);
  const kept: Found<T>[] = [];
  for (const each of sorted) {
    const last = kept.at(-1);
    if (last === undefined || each.from >= last.to) kept.push(each);
    else if (each.to - each.from > last.to - last.from) kept[kept.length - 1] = each;
  }
  return kept;
}

/** Code, links and addresses as characters no pattern reads. */
function masked(text: string): string {
  const blank = (from: string) => "\u0001".repeat(from.length);
  let out = text;
  for (const [from, to] of codeSpans(text)) {
    out = out.slice(0, from) + blank(out.slice(from, to)) + out.slice(to);
  }
  return out.replace(
    /\[\[[^\]]*\]\]|\[[^\]]*\]\([^)]*\)|<[^>]*>|(?:\p{L}+:\/\/|www\.)\S+/gu,
    blank,
  );
}

/** A word that looks like the start of a version or a chapter number. */
const NUMBERED =
  // "v", "nr", "no" only as words of their own: "TÜV 15. März" is a date.
  /(?:version|release|kapitel|chapter|abschnitt|section|punkt|seite|page|(?<!\p{L})(?:nr\.?|no\.?|v)|§)\s*$/iu;

/** Whether the match is one half of a range ("14-16 Uhr", "von 14 bis 16"). */
function ranged(text: string, from: number, to: number): boolean {
  return (
    /\d(?::\d\d)?(?: ?uhr| ?h)?\s*(?:[-\u2013\u2014~〜～]|\bbis\b|\bto\b)\s*$/iu.test(
      text.slice(0, from),
    ) || /^\s*(?:[-\u2013\u2014~〜～]|bis\b|to\b)\s*\d/iu.test(text.slice(to))
  );
}

/** The street names that hold a date: "Straße des 17. Juni", "Calle 2 de Mayo". */
const STREET =
  /(?:stra(?:ß|ss)e|platz|calle|avenida|plaza|via|piazza|viale|rue|avenue|boulevard|rua|praça|ulica|ul\.|plac|aleja|улица|ул\.|площадь|οδός|πλατεία|λεωφόρος)(?: (?:des|der|de|del|do|da|du))?\s*$/iu;
/** Where the street's word follows its name ("19 Mayıs caddesi"). */
const STREET_AFTER = /^\s*(?:caddesi|cad\.|sokağı|sokak|meydanı|bulvarı)/iu;

function dayOf(day: Day, today: string): string | null {
  if ("days" in day) return addDays(today, day.days);
  if ("weekday" in day) {
    if (day.nextWeek !== true) return nextWeekday(today, day.weekday);
    // Monday of the next week, then the day within it.
    return addDays(nextWeekday(today, 1), (day.weekday + 6) % 7);
  }
  const now = parseIso(today);
  if (now === null || day.month < 1 || day.month > 12 || day.day < 1) return null;
  const iso = (year: number) =>
    day.day <= daysIn(year, day.month) ? isoOf(year, day.month, day.day) : null;
  if (day.year !== null) {
    const written = iso(day.year);
    return written !== null && written >= today && parseIso(written) !== null ? written : null;
  }
  for (const year of [now.year, now.year + 1]) {
    const next = iso(year);
    // More than 300 days ahead is a day just past, not one a year from now.
    if (next !== null && next >= today) return next <= addDays(today, 300) ? next : null;
  }
  return null;
}

const PREFIX = /^([ \t]*)(?:([-*+]|\d{1,9}[.)])[ \t]+(\[([ xX])\][ \t]+)?)?/;

/** `content` without the phrase at its start or end, the separator it leaves behind tidied. */
function cut(content: string, from: number, to: number): string {
  const after = content.slice(to);
  if (from === 0) return after.replace(/^[\s,;:、，：]+/u, "").replace(/^[.!?。！？]+$/u, "");
  return content.slice(0, from).replace(/[\s,;:、，：]+$/u, "") + after;
}

/**
 * The one stretch of the line the day and the time make up, `null` when they stand apart or in its
 * middle.
 */
function phrase(text: string, found: { from: number; to: number }[], words: Lexicon | undefined) {
  const [first, second] = [...found].sort((a, b) => a.from - b.from);
  if (first === undefined) return null;
  // "明日の14時".
  const gap = words === undefined ? /^[\s,;:、，：の]*$/u : /^[\s,;:、，：]*$/u;
  if (second !== undefined && !gap.test(text.slice(first.to, second.from))) {
    return null;
  }
  const from = first.from;
  const to = (second ?? first).to;
  const atStart = from === 0;
  const atEnd = /^[\s.!?。！？]*$/u.test(text.slice(to));
  return atStart || atEnd ? { from, to, atEnd } : null;
}

/** Whether a word next to the phrase changes what it means. */
function vague(text: string, from: number, to: number, words: Lexicon | undefined): boolean {
  const before = text.slice(0, from);
  const after = text.slice(to);
  if (words === undefined) {
    // A space sets the day apart: then only a word of its own takes something from it.
    const rest = /^\s/u.test(after)
      ? /^(?:朝|昼|夕方?|夜|晩|晚|早|早上|上午|中午|下午|晚上|凌晨|夜里|午前|午後|次|の|は|も|が|を|で|へ|と|か|や|より|から|まで|頃|ごろ|之前|以前|之后|以后|前|后|起|开始|開始|到|至|和|或)(?!\S)|^[的之\d]/u.test(
          after.trimStart(),
        )
      : /^(?:朝|昼|夕|夜|晩|晚|早|上午|下午|中午|午前|午後|次|の|は|も|が|を|で|へ|と|か|や|より|から|まで|頃|ごろ|以|中|末|的|之|前|后|後|起|开始|開始|内|內|左右|凌晨|点|點|心|半|钟|鐘|和(?=[\d一二三四五六七八九十])|或|到|至|分|\d)/u.test(
          after,
        );
    return (
      /(?:昨日?|毎日?|每天?|先週?|上|第|再|週の?|朝|夕方?|夜|の|は|から|まで|と|や|より|晚上|早上|从|從|到|至|比|和|或|的|在|于|於|前|\d)\s*$/u.test(
        before,
      ) || rest
    );
  }
  const split = (part: string) => part.split(/[\s,;:!?.()]+/u).filter((word) => word !== "");
  const [previous, following] = [split(before), split(after)];
  const is = (source: string) => new RegExp(`^(?:${source})$`, "iu");
  const half = is(`${words.beside}|${words.particles}|.*\\d.*`);
  const next = following[0];
  const leadsOn =
    next !== undefined && words.trailing !== undefined && is(words.trailing).test(next);
  // "morgen in der Nacht", "heute von 14 bis 15": the preposition brings more of the time.
  const onward = leadsOn
    ? following.slice(1, 3).some((word) => is(`${words.daytime ?? ""}|.*\\d.*`).test(word))
    : next !== undefined && half.test(next);
  const last = previous.at(-1);
  return (
    onward ||
    (last !== undefined && half.test(last)) ||
    (next !== undefined && words.copula !== undefined && is(words.copula).test(next)) ||
    [...previous.slice(-3), ...following.slice(0, 3)].some((word) => is(words.near).test(word))
  );
}

/** Whether the number of "a las 9 …" is not a time after all, or not the whole of it. */
function counts(rest: string, words: Lexicon): boolean {
  if (new RegExp(`^\\s*(?:[%€$£°]|\\d|(?:${words.counted ?? "%"})(?![\\p{L}]))`, "iu").test(rest)) {
    return true;
  }
  const daytime = new RegExp(`^(?:${words.daytime ?? "%"})$`, "iu");
  return rest
    .split(/[\s,;:!?.()]+/u)
    .filter((word) => word !== "")
    .slice(0, 3)
    .some((word) => daytime.test(word));
}

/** Longer lines are prose, and every pattern would cost on each key. */
const MAX_LINE = 500;

/** "2. Januar 2027": a date, not the second item of a numbered list. */
function startsWithDate(line: string, language: Language): boolean {
  if (language === "ja" || language === "zh") return false;
  const words = LEXICONS[language];
  const short = (words.shortMonths ?? [])
    .filter((each) => each !== "")
    .map((each) => `(?:${each})\\.`);
  const months = [...(words.months ?? []), ...short].join("|");
  return new RegExp(`^[ \t]*\\d{1,2}\\. (?:${months})(?!\\p{L})`, "iu").test(line);
}

/**
 * What the words of `line` say, as a task in `language` read at `now`; `null` when there is no
 * clear day or time in it.
 */
export function phraseTask(line: string, language: Language, now: Date): PhraseTask | null {
  if (line.length > MAX_LINE) return null;
  const prefix = startsWithDate(line, language) ? /^([ \t]*)/.exec(line) : PREFIX.exec(line);
  const [start = "", indent = "", marker, box, ticked] = prefix ?? [];
  const content = line.slice(start.length).trimEnd();
  if (content === "" || /^[#>|]/.test(content) || (ticked !== undefined && ticked !== " ")) {
    return null;
  }
  if (lineDue(`- [ ] ${content}`) !== null || /@\d{4}-/.test(content)) return null;
  const text = masked(content);
  const read =
    language === "ja" || language === "zh" ? cjk(text, language) : alphabetic(text, language);
  const today = localIso(now);
  const weekdays = weekdayTokens(text, language);
  const days = withWeekdays(text, longest(read.days), longest(read.times), weekdays, today);
  if (days === null) return null;
  const times = longest(read.times).filter(
    (time) => !days.some((day) => time.from < day.to && time.to > day.from),
  );
  if (days.length > 1 || times.length > 1) return null;
  const day = days[0];
  const time = times[0];
  if (day === undefined) return null;
  if (time?.value.attached === true && !/^ *$/.test(text.slice(day.to, time.from))) return null;

  const words = language === "ja" || language === "zh" ? undefined : LEXICONS[language];
  const found = [day, time].filter((each) => each !== undefined);
  const span = phrase(text, found, words);
  if (span === null || vague(text, span.from, span.to, words)) return null;
  if (listed(text, span.from, span.to, weekdays)) return null;
  if (time?.value.weak === true && !span.atEnd) {
    const follows = /^ *$/.test(text.slice(day.to, time.from));
    if (time.value.strong !== true || !follows || words === undefined) return null;
  }
  if (time?.value.strong === true && words !== undefined && counts(text.slice(time.to), words)) {
    return null;
  }
  // A bare weekday in front of a long line is more likely the start of a sentence.
  if ("bare" in day.value && day.value.bare && time === undefined && !span.atEnd) {
    // "Freitag der 13." is a date of its own.
    if (content.split(/\s+/u).length > 5 || /^\s*(?:\p{L}+\s+)?\d/u.test(text.slice(span.to))) {
      return null;
    }
  }
  // "今天谢谢你": with nothing to set it apart, today alone is mostly the story of the day.
  const apart = /^\s/u.test(text.slice(span.to)) || /\s$/u.test(text.slice(0, span.from));
  const alone = "days" in day.value && day.value.days === 0;
  if (language === "zh" && alone && time === undefined && !apart) {
    return null;
  }
  for (const each of found) {
    const head = text.slice(0, each.from);
    if (ranged(text, each.from, each.to) || NUMBERED.test(head) || STREET.test(head)) return null;
    if (STREET_AFTER.test(text.slice(each.to))) return null;
  }
  if (words !== undefined) {
    // "heute morgen" and "last Friday" are about the day, "heute 14 Uhr" is a plain time.
    const head = text.slice(0, day.from);
    if (
      words.notBefore !== undefined &&
      new RegExp(`(?:^|\\s)(?:${words.notBefore}) $`, "iu").test(head)
    ) {
      return null;
    }
    if (
      words.notAfter !== undefined &&
      new RegExp(`^ (?:${words.notAfter})(?!\\p{L})`, "iu").test(text.slice(day.to))
    ) {
      return null;
    }
  }

  const clock =
    time === undefined
      ? null
      : `${String(time.value.hour).padStart(2, "0")}:${String(time.value.minute).padStart(2, "0")}`;
  const past =
    clock !== null &&
    clock <=
      `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
  const date = dayOf(day.value, today);
  if (date === today && past) return null;
  if (date === null || parseIso(date) === null) return null;

  const rest = cut(content, span.from, span.to);
  if (!/[\p{L}\p{N}]/u.test(rest)) return null;
  const head =
    box !== undefined ? start : marker !== undefined ? `${start}[ ] ` : `${indent}- [ ] `;
  const stamp = `@${date}${clock === null ? "" : ` ${clock}`}`;
  return { line: `${head}${rest} ${stamp}`, date, time: clock };
}
