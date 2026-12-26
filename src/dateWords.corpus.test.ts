// Everyday lines per language (ADR 0067): without an appointment nothing may be offered; with one,
// the exact task or nothing wrong.
import { describe, expect, it } from "vitest";

import { phraseTask } from "./dateWords";
import type { Language } from "./i18n";

/** Friday, 25 December 2026, 10:00 local time. */
const NOW = new Date(2026, 11, 25, 10, 0);

const NONE: Record<Language, string> = {
  de: "Milch und Brot kaufen;Der Film war gestern gut;Von morgen an sparen;Heute war viel los;Das Meeting dauert 2 Stunden;Kapitel 3.1. lesen;Raum 14 ist frei;Die Frist läuft morgen früh ab;Morgens immer Kaffee;Freitag ist mein Lieblingstag;Preis: 3,50 Euro;Wir sehen uns irgendwann;Öffnungszeiten 9 bis 18 Uhr;Seit Montag krank;Alles Gute für morgen;Ich denke an heute Abend;Nächste Woche Urlaub planen;Jeden Tag 10 Minuten üben;Hausnummer 25 Eingang B;Der Zug um 14 Uhr war voll",
  en: "Buy milk and eggs;The movie was great;See you sometime;Every Monday standup;Read chapter 3 tomorrow morning if possible;Good morning everyone;I may go later;March to the beat;Open 9 to 5;Price is 12.50;Version 2.1 is out;Since Friday nothing happened;Thanks for today;Ideas for next week;Room 14 is booked;We met last Tuesday;The 2 pm slot was taken;Run 5 km;Sunday roast recipe with gravy;Lessons from yesterday",
  es: "Comprar leche y pan;La película estuvo bien;Buenos días a todos;Todos los lunes gimnasio;Desde ayer sin luz;Mañana por la mañana veremos;El precio es 12,50;Calle Mayor 14;Abierto de 9 a 18;Gracias por hoy;Ideas para la semana que viene;Capítulo 3 del libro;Receta del domingo con patatas;El viernes pasado llovió;Sala 14 reservada;Correr 5 km;Hasta el lunes;Pan de hoy;Una taza de 1/2 litro;Tarta para mañana",
  fr: "Acheter du lait et du pain;Le film était bien;Bonjour à tous;Tous les lundis sport;Depuis hier sans courant;On verra demain matin;Le prix est 12,50;Salle 14 réservée;Ouvert de 9h à 18h;Merci pour aujourd'hui;Idées pour la semaine prochaine;Chapitre 3 du livre;Recette du dimanche;Vendredi dernier il a plu;Courir 5 km;Le journal d'aujourd'hui;Trajet de 2h30;Gâteau pour demain;Version 2.1 disponible;Jusqu'à vendredi fermé",
  it: "Comprare latte e pane;Il film era bello;Buongiorno a tutti;Ogni lunedì palestra;Da ieri senza luce;Vediamo domani mattina;Il prezzo è 12,50;Via Roma 14;Aperto dalle 9 alle 18;Grazie per oggi;Idee per la settimana prossima;Capitolo 3 del libro;Ricetta della domenica;Venerdì scorso pioveva;Correre 5 km;Il giornale di oggi;Viaggio di 2 ore;Torta per domani;Versione 2.1 disponibile;Fino a venerdì chiuso",
  pt: "Comprar leite e pão;O filme foi bom;Bom dia a todos;Toda segunda academia;Desde ontem sem luz;Vemos amanhã de manhã;O preço é 12,50;Sala 14 reservada;Aberto das 9 às 18;Obrigado por hoje;Ideias para a semana que vem;Capítulo 3 do livro;Receita de domingo com batatas;Sexta passada choveu;Correr 5 km;O jornal de hoje;Voo de 14 horas;Bolo para amanhã;A terça parte do valor;Fechado até sexta-feira de manhã",
  pl: "Kupić mleko i chleb;Film był dobry;Dzień dobry wszystkim;Każdy poniedziałek siłownia;Od wczoraj bez prądu;Zobaczymy jutro rano;Cena 12,50 zł;Sala 14 zajęta;Otwarte od 9 do 18;Dzięki za dzisiaj;Pomysły na przyszły tydzień;Rozdział 3 książki;Przepis na niedzielę z ziemniakami;W zeszły piątek padało;Przebiec 5 km;Gazeta z wczoraj;Lot trwa 2 godziny;Ciasto na jutro;Wersja 2.1 wydana;Zamknięte do piątku",
  ru: "Купить молоко и хлеб;Фильм был хороший;Доброе утро всем;Каждый понедельник спортзал;Со вчера нет света;Посмотрим завтра утром;Цена 12,50 рублей;Кабинет 14 занят;Открыто с 9 до 18;Спасибо за сегодня;Идеи на следующую неделю;Глава 3 книги;Рецепт на воскресенье с картошкой;В прошлую пятницу шёл дождь;Пробежать 5 км;Газета за сегодня;Полёт 8 часов;Торт на завтра;Версия 2.1 вышла;Закрыто до пятницы",
  tr: "Süt ve ekmek al;Film güzeldi;Herkese günaydın;Her pazartesi spor;Dünden beri elektrik yok;Yarın sabah bakarız;Fiyat 12,50 lira;14 numaralı oda dolu;9 ile 18 arası açık;Bugün için teşekkürler;Gelecek hafta fikirleri;Kitabın 3. bölümü;Pazar kahvaltısı tarifi;Geçen cuma yağmur yağdı;5 km koş;Bugünün gazetesi;Uçuş 2 saat sürüyor;Yarın için pasta;Sürüm 2.1 çıktı;Cumaya kadar kapalı",
  el: "Αγορά γάλα και ψωμί;Η ταινία ήταν καλή;Καλημέρα σε όλους;Κάθε Δευτέρα γυμναστήριο;Από χθες χωρίς ρεύμα;Θα δούμε αύριο το πρωί;Η τιμή είναι 12,50;Η αίθουσα 14 είναι κλειστή;Ανοιχτά από 9 έως 18;Ευχαριστώ για σήμερα;Ιδέες για την επόμενη εβδομάδα;Κεφάλαιο 3 του βιβλίου;Συνταγή για την Κυριακή με πατάτες;Την περασμένη Παρασκευή έβρεχε;Τρέξιμο 5 χλμ;Η εφημερίδα από σήμερα;Πτήση 2 ώρες;Τούρτα για αύριο;Τρίτη φορά φέτος;Κλειστά μέχρι την Παρασκευή το πρωί",
  ja: "牛乳とパンを買う;映画はよかった;おはようございます;毎週月曜日はジム;昨日から停電;明日の朝に確認する;値段は1250円;14号室は使用中;営業時間は9時から18時;今日はありがとう;来週のアイデア;本の第3章;日曜日のレシピ;先週の金曜日は雨;5キロ走る;今日の天気;飛行時間は2時間;明日のケーキ;バージョン2.1公開;金曜日まで休みの予定",
  zh: "买牛奶和面包;电影很好看;大家早上好;每周一健身;昨天开始停电;明天早上再看;价格是12.50元;14号房间有人;营业时间9点到18点;今天谢谢你;下周的想法;书的第3章;周日的菜谱;上周五下雨了;跑步5公里;今天的天气;飞行时间2小时;明天的蛋糕;版本2.1发布了;周五之前不营业",
};

/** The line and the task it must become. */
const SOME: Record<Language, [string, string][]> = {
  de: [
    ["Zahnarzt morgen", "Zahnarzt @2026-12-26"],
    ["Zahnarzt morgen um 14 Uhr", "Zahnarzt @2026-12-26 14:00"],
    ["heute 18 Uhr Training", "Training @2026-12-25 18:00"],
    ["Miete überweisen bis Montag", "Miete überweisen @2026-12-28"],
    ["Paket abholen am Dienstag", "Paket abholen @2026-12-29"],
    ["übermorgen Oma anrufen", "Oma anrufen @2026-12-27"],
    ["Elternabend am 12.01. 19:30", "Elternabend @2027-01-12 19:30"],
    ["TÜV 15. März", "TÜV @2027-03-15"],
    ["Angebot schicken in 3 Tagen", "Angebot schicken @2026-12-28"],
    ["Steuer abgeben 2027-05-31", "Steuer abgeben @2027-05-31"],
  ],
  en: [
    ["Dentist tomorrow", "Dentist @2026-12-26"],
    ["Call Sam today at 6 pm", "Call Sam @2026-12-25 18:00"],
    ["Pay rent on Monday", "Pay rent @2026-12-28"],
    ["Submit report by next Friday", "Submit report @2027-01-01"],
    ["Gym Tuesday 7:30", "Gym @2026-12-29 07:30"],
    ["Renew passport 15 March", "Renew passport @2027-03-15"],
    ["Party Jan 2", "Party @2027-01-02"],
    ["Follow up in 3 days", "Follow up @2026-12-28"],
    ["tomorrow 9 am standup", "standup @2026-12-26 09:00"],
    ["Taxes due 2027-04-15", "Taxes due @2027-04-15"],
  ],
  es: [
    ["Dentista mañana", "Dentista @2026-12-26"],
    ["Llamar a Ana hoy a las 18", "Llamar a Ana @2026-12-25 18:00"],
    ["Pagar alquiler el lunes", "Pagar alquiler @2026-12-28"],
    ["Gimnasio el martes a las 7:30", "Gimnasio @2026-12-29 07:30"],
    ["Renovar pasaporte 15 de marzo", "Renovar pasaporte @2027-03-15"],
    ["Enviar informe en 3 días", "Enviar informe @2026-12-28"],
    ["mañana a las 9 reunión", "reunión @2026-12-26 09:00"],
    ["Cena pasado mañana", "Cena @2026-12-27"],
    ["Fiesta el 2 de enero", "Fiesta @2027-01-02"],
    ["Impuestos 2027-04-15", "Impuestos @2027-04-15"],
  ],
  fr: [
    ["Dentiste demain", "Dentiste @2026-12-26"],
    ["Appeler Anne aujourd'hui à 18h", "Appeler Anne @2026-12-25 18:00"],
    ["Payer le loyer lundi", "Payer le loyer @2026-12-28"],
    ["Sport mardi à 7h30", "Sport @2026-12-29 07:30"],
    ["Passeport 15 mars", "Passeport @2027-03-15"],
    ["Envoyer le rapport dans 3 jours", "Envoyer le rapport @2026-12-28"],
    ["demain 9h réunion", "réunion @2026-12-26 09:00"],
    ["Dîner après-demain", "Dîner @2026-12-27"],
    ["Fête le 2 janvier", "Fête @2027-01-02"],
    ["Impôts 2027-04-15", "Impôts @2027-04-15"],
  ],
  it: [
    ["Dentista domani", "Dentista @2026-12-26"],
    ["Chiamare Anna oggi alle 18", "Chiamare Anna @2026-12-25 18:00"],
    ["Pagare l'affitto lunedì", "Pagare l'affitto @2026-12-28"],
    ["Palestra martedì alle 7:30", "Palestra @2026-12-29 07:30"],
    ["Passaporto 15 marzo", "Passaporto @2027-03-15"],
    ["Inviare il rapporto tra 3 giorni", "Inviare il rapporto @2026-12-28"],
    ["domani alle 9 riunione", "riunione @2026-12-26 09:00"],
    ["Cena dopodomani", "Cena @2026-12-27"],
    ["Festa il 2 gennaio", "Festa @2027-01-02"],
    ["Tasse 2027-04-15", "Tasse @2027-04-15"],
  ],
  pt: [
    ["Dentista amanhã", "Dentista @2026-12-26"],
    ["Ligar para Ana hoje às 18h", "Ligar para Ana @2026-12-25 18:00"],
    ["Pagar aluguel na segunda-feira", "Pagar aluguel @2026-12-28"],
    ["Academia na terça às 7:30", "Academia @2026-12-29 07:30"],
    ["Passaporte 15 de março", "Passaporte @2027-03-15"],
    ["Enviar relatório em 3 dias", "Enviar relatório @2026-12-28"],
    ["amanhã às 9h reunião", "reunião @2026-12-26 09:00"],
    ["Jantar depois de amanhã", "Jantar @2026-12-27"],
    ["Festa 2 de janeiro", "Festa @2027-01-02"],
    ["Impostos 2027-04-15", "Impostos @2027-04-15"],
  ],
  pl: [
    ["Dentysta jutro", "Dentysta @2026-12-26"],
    ["Zadzwonić do Ani dzisiaj o 18:00", "Zadzwonić do Ani @2026-12-25 18:00"],
    ["Zapłacić czynsz w poniedziałek", "Zapłacić czynsz @2026-12-28"],
    ["Siłownia we wtorek o 7:30", "Siłownia @2026-12-29 07:30"],
    ["Paszport 15 marca", "Paszport @2027-03-15"],
    ["Wysłać raport za 3 dni", "Wysłać raport @2026-12-28"],
    ["jutro o 9:00 spotkanie", "spotkanie @2026-12-26 09:00"],
    ["Kolacja pojutrze", "Kolacja @2026-12-27"],
    ["Impreza 2 stycznia", "Impreza @2027-01-02"],
    ["Podatki 15.04.2027", "Podatki @2027-04-15"],
  ],
  ru: [
    ["Стоматолог завтра", "Стоматолог @2026-12-26"],
    ["Позвонить Ане сегодня в 18:00", "Позвонить Ане @2026-12-25 18:00"],
    ["Оплатить аренду в понедельник", "Оплатить аренду @2026-12-28"],
    ["Спортзал во вторник в 7:30", "Спортзал @2026-12-29 07:30"],
    ["Паспорт 15 марта", "Паспорт @2027-03-15"],
    ["Отправить отчёт через 3 дня", "Отправить отчёт @2026-12-28"],
    ["завтра в 9:00 встреча", "встреча @2026-12-26 09:00"],
    ["Ужин послезавтра", "Ужин @2026-12-27"],
    ["Праздник 2 января", "Праздник @2027-01-02"],
    ["Налоги 15.04.2027", "Налоги @2027-04-15"],
  ],
  tr: [
    ["Dişçi yarın", "Dişçi @2026-12-26"],
    ["Ayşe'yi ara bugün saat 18", "Ayşe'yi ara @2026-12-25 18:00"],
    ["Kirayı öde pazartesi", "Kirayı öde @2026-12-28"],
    ["Spor salı saat 7:30", "Spor @2026-12-29 07:30"],
    ["Pasaport 15 mart", "Pasaport @2027-03-15"],
    ["Raporu gönder 3 gün sonra", "Raporu gönder @2026-12-28"],
    ["yarın saat 9 toplantı", "toplantı @2026-12-26 09:00"],
    ["Akşam yemeği öbür gün", "Akşam yemeği @2026-12-27"],
    ["Parti 2 ocak", "Parti @2027-01-02"],
    ["Vergi 15.04.2027", "Vergi @2027-04-15"],
  ],
  el: [
    ["Οδοντίατρος αύριο", "Οδοντίατρος @2026-12-26"],
    ["Τηλέφωνο στην Άννα σήμερα στις 18:00", "Τηλέφωνο στην Άννα @2026-12-25 18:00"],
    ["Ενοίκιο τη Δευτέρα", "Ενοίκιο @2026-12-28"],
    ["Γυμναστήριο την Τρίτη στις 7:30", "Γυμναστήριο @2026-12-29 07:30"],
    ["Διαβατήριο 15 Μαρτίου", "Διαβατήριο @2027-03-15"],
    ["Αναφορά σε 3 μέρες", "Αναφορά @2026-12-28"],
    ["αύριο στις 9:00 συνάντηση", "συνάντηση @2026-12-26 09:00"],
    ["Δείπνο μεθαύριο", "Δείπνο @2026-12-27"],
    ["Πάρτι 2 Ιανουαρίου", "Πάρτι @2027-01-02"],
    ["Φόροι 15/04/2027", "Φόροι @2027-04-15"],
  ],
  ja: [
    ["歯医者 明日", "歯医者 @2026-12-26"],
    ["今日18時に電話", "電話 @2026-12-25 18:00"],
    ["月曜日に家賃を払う", "家賃を払う @2026-12-28"],
    ["火曜日 7:30 ジム", "ジム @2026-12-29 07:30"],
    ["3月15日 パスポート更新", "パスポート更新 @2027-03-15"],
    ["3日後に報告", "報告 @2026-12-28"],
    ["明日9時 打ち合わせ", "打ち合わせ @2026-12-26 09:00"],
    ["明後日 夕食", "夕食 @2026-12-27"],
    ["1月2日 パーティー", "パーティー @2027-01-02"],
    ["2027-04-15 税金", "税金 @2027-04-15"],
  ],
  zh: [
    ["明天看牙医", "看牙医 @2026-12-26"],
    ["今天18点打电话", "打电话 @2026-12-25 18:00"],
    ["周一交房租", "交房租 @2026-12-28"],
    ["周二7:30健身", "健身 @2026-12-29 07:30"],
    ["3月15日更新护照", "更新护照 @2027-03-15"],
    ["3天后交报告", "交报告 @2026-12-28"],
    ["明天9点开会", "开会 @2026-12-26 09:00"],
    ["后天聚餐", "聚餐 @2026-12-27"],
    ["1月2日派对", "派对 @2027-01-02"],
    ["2027-04-15报税", "报税 @2027-04-15"],
  ],
};

const languages: readonly Language[] = [
  "de",
  "en",
  "es",
  "fr",
  "it",
  "pt",
  "pl",
  "ru",
  "tr",
  "el",
  "ja",
  "zh",
];

const read = (line: string, language: Language) => phraseTask(line, language, NOW)?.line ?? null;

describe("phraseTask on everyday lines", () => {
  it.each(languages)("offers nothing without an appointment (%s)", (language) => {
    const lines = NONE[language].split(";");
    expect(lines).toHaveLength(20);
    const offered = lines.flatMap((line) => {
      const found = phraseTask(line, language, NOW);
      return found === null ? [] : [`${line} -> ${found.line}`];
    });
    // A weekday in front of a short line is offered ("Freitag Zahnarzt"), so this one is too.
    const known = new Set([
      "Sunday roast recipe with gravy -> - [ ] roast recipe with gravy @2026-12-27",
    ]);
    expect(offered.filter((each) => !known.has(each))).toEqual([]);
  });

  it.each(languages)("reads an appointment rightly (%s)", (language) => {
    const cases = SOME[language];
    expect(cases).toHaveLength(10);
    const got = cases.map(([line]) => phraseTask(line, language, NOW)?.line ?? null);
    expect(got).toEqual(cases.map(([, wanted]) => `- [ ] ${wanted}`));
  });

  // Weekdays beside dates and times, short forms and deadlines, each with its counter-examples.
  it("takes a weekday beside a date for the same day, if both agree", () => {
    const cases: [Language, string, string][] = [
      ["de", "Zahnarzt am Montag, den 11. Januar um 14 Uhr", "Zahnarzt @2027-01-11 14:00"],
      ["de", "Montag, 11.1. Zahnarzt", "Zahnarzt @2027-01-11"],
      ["de", "Zahnarzt Mo 11.1. 14 Uhr", "Zahnarzt @2027-01-11 14:00"],
      ["de", "Zahnarzt 11.1. (Mo)", "Zahnarzt @2027-01-11"],
      ["en", "dentist Mon Jan 11", "dentist @2027-01-11"],
      ["en", "dentist Monday, Jan 11 at 2pm", "dentist @2027-01-11 14:00"],
      ["fr", "dentiste lundi 11 janvier à 14h", "dentiste @2027-01-11 14:00"],
      ["es", "dentista lun 11 de enero", "dentista @2027-01-11"],
      ["it", "dentista lun 11 gennaio", "dentista @2027-01-11"],
      ["pt", "dentista seg 11 de janeiro", "dentista @2027-01-11"],
      ["pt", "dentista segunda, 11 de janeiro", "dentista @2027-01-11"],
      ["pl", "dentysta pon 11 stycznia", "dentysta @2027-01-11"],
      ["ru", "врач пн 11 января", "врач @2027-01-11"],
      ["tr", "dişçi Pzt 11 Ocak", "dişçi @2027-01-11"],
      ["el", "γιατρός Δευ 11 Ιανουαρίου", "γιατρός @2027-01-11"],
      ["el", "γιατρός Δευτέρα 11 Ιανουαρίου", "γιατρός @2027-01-11"],
      ["ja", "歯医者 1月11日(月) 14時", "歯医者 @2027-01-11 14:00"],
      ["zh", "1月11日周一14点看牙", "看牙 @2027-01-11 14:00"],
    ];
    for (const [language, line, wanted] of cases) {
      expect(read(line, language), line).toBe(`- [ ] ${wanted}`);
    }
    for (const [language, line] of [
      ["de", "Zahnarzt Di 11.1. 14 Uhr"],
      ["de", "Zahnarzt am Dienstag, den 11. Januar"],
      ["en", "dentist Tue Jan 11"],
      ["ja", "歯医者 1月11日(火)"],
      ["zh", "1月11日周二14点看牙"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("takes a short or ambiguous weekday beside a clear time", () => {
    const cases: [Language, string, string][] = [
      ["de", "Zahnarzt Mo 14 Uhr", "Zahnarzt @2026-12-28 14:00"],
      ["de", "Zahnarzt Fr. 14 Uhr", "Zahnarzt @2027-01-01 14:00"],
      ["en", "dentist Mon 2pm", "dentist @2026-12-28 14:00"],
      ["es", "dentista lun a las 14", "dentista @2026-12-28 14:00"],
      ["it", "dentista lun alle 14", "dentista @2026-12-28 14:00"],
      ["fr", "dentiste lun 14h", "dentiste @2026-12-28 14:00"],
      ["pt", "dentista seg às 14h", "dentista @2026-12-28 14:00"],
      ["pt", "dentista quinta às 14h", "dentista @2026-12-31 14:00"],
      ["pt", "dentista sexta às 14:00", "dentista @2027-01-01 14:00"],
      ["pl", "dentysta pon o 14:00", "dentysta @2026-12-28 14:00"],
      ["ru", "врач пн в 14:00", "врач @2026-12-28 14:00"],
      ["ru", "врач среда 14:00", "врач @2026-12-30 14:00"],
      ["tr", "dişçi Pzt saat 14:00", "dişçi @2026-12-28 14:00"],
      ["tr", "dişçi pazar saat 14:00", "dişçi @2026-12-27 14:00"],
      ["el", "γιατρός Δευ στις 14:00", "γιατρός @2026-12-28 14:00"],
      ["el", "γιατρός Δευτέρα στις 14:00", "γιατρός @2026-12-28 14:00"],
      ["el", "γιατρός Τρίτη στις 14:00", "γιατρός @2026-12-29 14:00"],
      ["pt", "na segunda comprar pão", "comprar pão @2026-12-28"],
    ];
    for (const [language, line, wanted] of cases) {
      expect(read(line, language), line).toBe(`- [ ] ${wanted}`);
    }
    for (const [language, line] of [
      ["de", "Zahnarzt Mo"],
      ["de", "er kam so 14 Uhr"],
      ["en", "he sat 2pm"],
      ["pt", "sexta edição"],
      ["el", "τρίτη φορά"],
      ["ru", "среда обитания"],
      ["tr", "pazar alışverişi"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("reads the usual forms of dates and deadlines", () => {
    const cases: [Language, string, string][] = [
      ["en", "dentist Jan 12 at 7pm", "dentist @2027-01-12 19:00"],
      ["en", "dentist Jan 12 7pm", "dentist @2027-01-12 19:00"],
      ["en", "January 2 dentist", "dentist @2027-01-02"],
      ["en", "May 5 dentist", "dentist @2027-05-05"],
      ["fr", "payer loyer le 1er janvier", "payer loyer @2027-01-01"],
      ["it", "1° gennaio festa", "festa @2027-01-01"],
      ["de", "Zahnarzt 11. Jan. 14 Uhr", "Zahnarzt @2027-01-11 14:00"],
      ["es", "dentista 11 de ene.", "dentista @2027-01-11"],
      ["fr", "dentiste 11 janv.", "dentiste @2027-01-11"],
      ["it", "dentista 11 gen.", "dentista @2027-01-11"],
      ["pt", "dentista 11 jan.", "dentista @2027-01-11"],
      ["pl", "dentysta 11 sty.", "dentysta @2027-01-11"],
      ["ru", "врач 11 янв.", "врач @2027-01-11"],
      ["tr", "dişçi 11 Oca.", "dişçi @2027-01-11"],
      ["el", "γιατρός 11 Ιαν.", "γιατρός @2027-01-11"],
      ["zh", "明天11点和小王开会", "和小王开会 @2026-12-26 11:00"],
      ["zh", "周五之前交报告", "交报告 @2027-01-01"],
      ["ja", "明日の14時 会議", "会議 @2026-12-26 14:00"],
      ["ja", "明日の14時に会議", "会議 @2026-12-26 14:00"],
      ["ja", "レポート 金曜日まで", "レポート @2027-01-01"],
      ["el", "ενοίκιο μέχρι 1 Ιανουαρίου", "ενοίκιο @2027-01-01"],
      ["el", "ενοίκιο μέχρι τη Δευτέρα", "ενοίκιο @2026-12-28"],
      ["el", "αναφορά μέχρι Παρασκευή", "αναφορά @2027-01-01"],
      ["tr", "rapor cumaya kadar", "rapor @2027-01-01"],
    ];
    for (const [language, line, wanted] of cases) {
      expect(read(line, language), line).toBe(`- [ ] ${wanted}`);
    }
    for (const [language, line] of [
      ["en", "may 12 people"],
      ["en", "march 10 miles"],
      ["en", "5 may be long"],
      ["zh", "明天上午看牙"],
      ["ja", "金曜日まで休みの予定"],
      ["tr", "Cumaya kadar kapalı"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("offers nothing for a line that names two weekdays", () => {
    for (const [language, line] of [
      ["de", "Yoga Mo + Mi 14 Uhr"],
      ["de", "Yoga Mo, Mi, Fr 14 Uhr"],
      ["de", "Yoga Mo. u. Mi. 14 Uhr"],
      ["de", "Yoga Montag und Mittwoch 14 Uhr"],
      ["de", "Yoga (Mo) / Mi 14 Uhr"],
      ["de", "Yoga Mo 14 Uhr, Mi"],
      ["en", "yoga Mon & Wed 2pm"],
      ["es", "yoga lun y mié a las 14"],
      ["fr", "yoga lun et mer 14h"],
      ["it", "yoga lun e mer alle 14"],
      ["pt", "yoga segunda, quarta às 14h"],
      ["pl", "joga pon i śr o 14:00"],
      ["pl", "joga pn, śr 14:00"],
      ["ru", "йога пн и ср в 14:00"],
      ["tr", "yoga Pzt ve Çar saat 14:00"],
      ["el", "γιόγκα Τρίτη & Πέμπτη στις 14:00"],
      ["ja", "ヨガ (月)(水) 14時"],
      ["zh", "瑜伽 周一、周三 14点"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
    // "mar" is the sea here, not a second day.
    expect(read("Hotel del mar lunes 14:00", "es")).toBe("- [ ] Hotel del mar @2026-12-28 14:00");
  });

  it("reads a short weekday in small letters beside a date only", () => {
    expect(read("dentist mon jan 11 2pm", "en")).toBe("- [ ] dentist @2027-01-11 14:00");
    expect(read("Zahnarzt mo 11.1. 14 Uhr", "de")).toBe("- [ ] Zahnarzt @2027-01-11 14:00");
    expect(read("dişçi pzt 11 ocak", "tr")).toBe("- [ ] dişçi @2027-01-11");
    expect(read("dentysta pn 14:00", "pl")).toBe("- [ ] dentysta @2026-12-28 14:00");
    expect(read("dentysta pn 11 stycznia 14:00", "pl")).toBe("- [ ] dentysta @2027-01-11 14:00");
    expect(read("dentysta pn 12 stycznia", "pl")).toBeNull();
    expect(read("γιατρός Τρι 12 Ιανουαρίου", "el")).toBe("- [ ] γιατρός @2027-01-12");
    expect(read("dentist tue jan 11 2pm", "en")).toBeNull();
    expect(read("so 14 Uhr Kaffee", "de")).toBeNull();
    expect(read("we sat 2 pm", "en")).toBeNull();
  });
});
