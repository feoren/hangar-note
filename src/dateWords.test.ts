import { describe, expect, it } from "vitest";

import { phraseTask } from "./dateWords";
import type { Language } from "./i18n";

/** Friday, 25 December 2026, 10:00 local time. */
const NOW = new Date(2026, 11, 25, 10, 0);

const read = (line: string, language: Language = "de", now = NOW) =>
  phraseTask(line, language, now)?.line ?? null;

describe("phraseTask", () => {
  it("turns a line into a task with the date and time, the rest word for word", () => {
    expect(read("morgen 14 Uhr Zahnarzt")).toBe("- [ ] Zahnarzt @2026-12-26 14:00");
    expect(read("Zahnarzt morgen um 14:30")).toBe("- [ ] Zahnarzt @2026-12-26 14:30");
    expect(read("- Zahnarzt morgen")).toBe("- [ ] Zahnarzt @2026-12-26");
    expect(read("  * [ ] Zahnarzt, übermorgen")).toBe("  * [ ] Zahnarzt @2026-12-27");
    expect(read("1. Zahnarzt Dr. Ö  (neu) morgen.")).toBe(
      "1. [ ] Zahnarzt Dr. Ö  (neu). @2026-12-26",
    );
    expect(read("Bericht abgeben bis Freitag")).toBe("- [ ] Bericht abgeben @2027-01-01");
    // In the middle of a sentence nothing is offered.
    expect(read("Bericht bis Freitag abgeben")).toBeNull();
    expect(read("morgen, 14 Uhr: Zahnarzt")).toBe("- [ ] Zahnarzt @2026-12-26 14:00");
  });

  it("reads the German forms", () => {
    const day = (line: string) => phraseTask(line, "de", NOW);
    expect(day("x heute")?.date).toBe("2026-12-25");
    expect(day("x nächsten Freitag")?.date).toBe("2027-01-01");
    expect(day("x am Montag")?.date).toBe("2026-12-28");
    expect(day("x in 3 Tagen")?.date).toBe("2026-12-28");
    expect(day("x am 31.12.")?.date).toBe("2026-12-31");
    expect(day("x 25.12.2027")?.date).toBe("2027-12-25");
    expect(day("x 2027-03-01")?.date).toBe("2027-03-01");
    expect(day("x 3. Januar")?.date).toBe("2027-01-03");
    expect(day("x heute 14 Uhr 30")?.time).toBe("14:30");
    expect(day("x morgen um 9")?.time).toBe("09:00");
  });

  it("offers nothing without a day it knows, whatever the time says", () => {
    const cases: [Language, string][] = [
      ["de", "Anruf 14 Uhr"],
      ["de", "Zahnarzt 3.1. 14 Uhr"],
      ["de", "Zahnarzt am 5. um 14 Uhr"],
      ["de", "Zahnarzt täglich 14 Uhr"],
      ["de", "Zahnarzt Heiligabend 14 Uhr"],
      ["de", "Arzt gestern 14 Uhr"],
      ["de", "DIN 14 Uhr"],
      ["en", "dentist 1/5 2pm"],
      ["en", "call yesterday at 2 pm"],
      ["pt", "dentista ontem às 14h30"],
      ["fr", "dentiste hier à 14h30"],
      ["fr", "durée 2h30"],
      ["es", "dentista ayer a las 14 h"],
      ["ru", "врач вчера в 14 часов"],
      ["tr", "dişçi dün saat 14:30"],
      ["ja", "会議 おととい 14時"],
      ["zh", "开会 昨天 14点"],
      ["zh", "14点心"],
      ["zh", "5点建议"],
    ];
    for (const [language, line] of cases) expect(read(line, language), line).toBeNull();
  });

  it("leaves nothing half behind where it cuts", () => {
    const cases: [Language, string, string | null][] = [
      ["fr", "vendredi 14h réunion", "- [ ] réunion @2027-01-01 14:00"],
      ["fr", "demain 14h dentiste", "- [ ] dentiste @2026-12-26 14:00"],
      ["fr", "rapport pour vendredi", "- [ ] rapport @2027-01-01"],
      ["es", "mañana a las 3 de la tarde dentista", null],
      ["es", "desde el lunes", null],
      ["es", "hasta mañana", null],
      ["de", "Rezept für morgen", null],
      ["de", "Rechnung vom 31.12.", null],
      ["en", "notes from today", null],
      ["it", "giornale di oggi", null],
      ["pl", "gazeta z dzisiaj", null],
      ["ja", "明日の朝 病院", null],
      ["ja", "明日から 休み", null],
      ["ja", "今日の新聞", null],
      ["zh", "今天的报纸", null],
      ["pt", "amanhã de manhã médico", null],
    ];
    for (const [language, line, wanted] of cases) expect(read(line, language), line).toBe(wanted);
  });

  it("takes two words before a day, and a date after a word that ends in v", () => {
    expect(read("Submit report by next Friday", "en")).toBe("- [ ] Submit report @2027-01-01");
    expect(read("TÜV 15. März")).toBe("- [ ] TÜV @2027-03-15");
  });

  it("keeps a preposition after the day with the words that follow", () => {
    const cases: [Language, string, string][] = [
      ["de", "morgen mit Anna essen", "mit Anna essen @2026-12-26"],
      ["en", "tomorrow with Anna", "with Anna @2026-12-26"],
      ["es", "mañana con Anna cenar", "con Anna cenar @2026-12-26"],
      ["fr", "demain chez le médecin", "chez le médecin @2026-12-26"],
      ["it", "domani con Anna a cena", "con Anna a cena @2026-12-26"],
      ["pt", "amanhã com a Ana", "com a Ana @2026-12-26"],
      ["pl", "jutro z Anią obiad", "z Anią obiad @2026-12-26"],
      ["ru", "завтра с Аней обед", "с Аней обед @2026-12-26"],
      ["el", "αύριο με την Άννα", "με την Άννα @2026-12-26"],
      ["de", "morgen nach der Arbeit einkaufen", "nach der Arbeit einkaufen @2026-12-26"],
    ];
    for (const [language, line, wanted] of cases) {
      expect(read(line, language), line).toBe(`- [ ] ${wanted}`);
    }
    for (const [language, line] of [
      ["de", "morgen in der Nacht fahren"],
      ["de", "morgen bis abends"],
      ["de", "morgen von 14 bis 15 lernen"],
      ["de", "morgen ist Feiertag"],
      ["en", "tomorrow in the morning run"],
      ["en", "tomorrow after 5 call"],
      ["pt", "amanhã de manhã médico"],
      ["ja", "明日の朝 病院"],
      ["zh", "今天的报纸"],
      ["tr", "yarın için pasta"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("reads an hour after a clear word of the clock, right after the day", () => {
    const cases: [Language, string, string][] = [
      ["es", "mañana a las 9 reunión", "reunión"],
      ["it", "domani alle 9 riunione", "riunione"],
      ["tr", "yarın saat 9 toplantı", "toplantı"],
      ["pt", "amanhã às 9 reunião", "reunião"],
      ["el", "αύριο στις 9 συνάντηση", "συνάντηση"],
      ["ru", "завтра в 9 часов встреча", "встреча"],
      ["en", "tomorrow at 9 dentist", "dentist"],
      ["fr", "demain à 9h réunion", "réunion"],
      ["de", "morgen um 9 Uhr Zahnarzt", "Zahnarzt"],
      ["pl", "jutro o godz. 9 spotkanie", "spotkanie"],
    ];
    for (const [language, line, rest] of cases) {
      expect(read(line, language), line).toBe(`- [ ] ${rest} @2026-12-26 09:00`);
    }
    for (const [language, line] of [
      ["es", "mañana a las 3 de la tarde dentista"],
      ["es", "mañana a las 9 de la noche cena"],
      ["es", "mañana a las 9 y media reunión"],
      ["es", "mañana a las 9 personas"],
      ["it", "domani alle 9 e mezza riunione"],
      ["pt", "amanhã às 9 e meia reunião"],
      ["en", "tomorrow at 9 percent"],
      ["en", "tomorrow at 9 thirty"],
      ["en", "tomorrow at 9 in the evening"],
      ["en", "tomorrow at 9 € each"],
      ["en", "tomorrow at 9 12 people"],
      ["tr", "yarın saat 9 buçukta toplantı"],
      ["el", "αύριο στις 9 το βράδυ"],
      ["de", "morgen um 14 gestiegen"],
      ["de", "morgen um 9 Zahnarzt"],
      ["pl", "jutro o 9 spotkanie"],
      ["ru", "завтра в 9 раз"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("offers nothing that would leave a mangled rest or name another date", () => {
    for (const [language, line] of [
      ["en", "tomorrow at 9 sharp"],
      ["es", "mañana a las 9 en punto"],
      ["pt", "amanhã às 9 em ponto"],
      ["it", "domani alle 9 in punto"],
      ["tr", "yarın saat 9 sularında"],
      ["es", "hoy en día todo es caro"],
      ["pt", "hoje em dia é assim"],
      ["de", "Freitag der 13."],
      ["en", "Friday the 13th"],
      // Another day than the word says.
      ["de", "heute in acht Tagen Probe"],
      ["en", "today in three days"],
      ["fr", "aujourd'hui en huit"],
      ["it", "oggi a otto giorni"],
      ["es", "hoy en ocho días"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("reads a weekday in front of a short line", () => {
    expect(read("Freitag Zahnarzt")).toBe("- [ ] Zahnarzt @2027-01-01");
    expect(read("friday dentist", "en")).toBe("- [ ] dentist @2027-01-01");
    expect(read("viernes dentista", "es")).toBe("- [ ] dentista @2027-01-01");
    for (const [language, line] of [
      ["de", "Freitag war schön"],
      ["de", "Freitags Sport"],
      ["de", "jeden Freitag Sport"],
      ["de", "Freitag ist mein Lieblingstag"],
      ["de", "Freitag kommt der Klempner wegen der Heizung"],
      ["en", "Friday was great"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("takes a space in Japanese and Chinese as a clear end of the day", () => {
    expect(read("明後日 夕食", "ja")).toBe("- [ ] 夕食 @2026-12-27");
    expect(read("今天 开会", "zh")).toBe("- [ ] 开会 @2026-12-25");
    for (const [language, line] of [
      ["ja", "明日 朝 病院"],
      ["ja", "明日 から 休み"],
      ["ja", "明後日夕食"],
      ["zh", "今天开会"],
      ["zh", "今天 的报纸"],
      ["zh", "明天 早上 跑步"],
    ] as const) {
      expect(read(line, language), line).toBeNull();
    }
  });

  it("leaves fixed names and places alone", () => {
    const cases: [Language, string][] = [
      ["es", "Viernes Santo"],
      ["fr", "Vendredi saint"],
      ["fr", "mardi gras"],
      ["it", "Venerdì Santo"],
      ["pt", "Sexta-feira Santa"],
      ["pl", "Wielki Piątek"],
      ["ru", "Страстная пятница"],
      ["ru", "чёрная пятница"],
      ["el", "Μεγάλη Παρασκευή"],
      ["tr", "Kara cuma"],
      ["fr", "rue du 4 septembre"],
      ["pl", "plac 1 maja"],
      ["ru", "площадь 1 мая"],
      ["tr", "19 Mayıs caddesi"],
      ["el", "πλατεία 1 Μαΐου"],
      ["tr", "pazar alışverişi"],
      ["en", "5 may be long"],
    ];
    for (const [language, line] of cases) expect(read(line, language), line).toBeNull();
  });

  it("handles the turn of the year, leap days and past days", () => {
    expect(read("x 2.1.2027")).toBe("- [ ] x @2027-01-02");
    expect(read("x am 2.1.")).toBe("- [ ] x @2027-01-02");
    // Yesterday's day without a year is not next year's.
    expect(read("x am 24.12.")).toBeNull();
    expect(read("x 24.12.2026")).toBeNull();
    expect(read("x 29.02.2027")).toBeNull();
    expect(phraseTask("x am 29.2.", "de", new Date(2027, 11, 1))?.date).toBe("2028-02-29");
    expect(read("x heute 9 Uhr")).toBeNull();
    // The day of the change to summer time: days are counted on the calendar.
    expect(phraseTask("x morgen", "de", new Date(2027, 2, 27, 23, 30))?.date).toBe("2027-03-28");
  });

  it("would rather recognize nothing than something wrong", () => {
    for (const line of [
      "Version 25.12. ist da",
      "v1.2.3 morgenstern",
      "Release 3.1. testen",
      "2.3. Ergebnisse",
      "Preis 12.50 €",
      "Hauptstraße 14",
      "Guten Morgen zusammen",
      "Der Morgen war schön",
      "heute morgen gesehen",
      "Freitags immer",
      "letzten Freitag",
      "jeden Montag Sport",
      "Treffen 14-16 Uhr",
      "von 14 Uhr bis 16 Uhr",
      "morgen oder übermorgen",
      "Johannes 3:16",
      "`morgen` im Code",
      "Siehe [[Plan morgen]]",
      "[morgen](https://x.example/morgen)",
      "https://x.example/25.12.2027",
      "| morgen | 14 Uhr |",
      "# Plan für morgen",
      "> morgen 14 Uhr",
      "- [x] morgen erledigt",
      "- [ ] schon @2026-12-30 morgen",
      "morgen 14 Uhr",
      "",
    ]) {
      expect(read(line), line).toBeNull();
    }
  });

  it("reads each language's usual forms", () => {
    const cases: [Language, string, string][] = [
      ["en", "Dentist tomorrow at 2 pm", "- [ ] Dentist @2026-12-26 14:00"],
      ["en", "Dentist next Friday 14:30", "- [ ] Dentist @2027-01-01 14:30"],
      ["en", "Report in 3 days", "- [ ] Report @2026-12-28"],
      ["en", "Party Dec 31", "- [ ] Party @2026-12-31"],
      ["en", "Party 31 December 2027", "- [ ] Party @2027-12-31"],
      ["es", "dentista mañana a las 14", "- [ ] dentista @2026-12-26 14:00"],
      ["es", "Fiesta el 31 de diciembre", "- [ ] Fiesta @2026-12-31"],
      ["fr", "Dentiste demain à 14h30", "- [ ] Dentiste @2026-12-26 14:30"],
      ["fr", "Réunion vendredi prochain", "- [ ] Réunion @2027-01-01"],
      ["it", "Dentista domani alle 14", "- [ ] Dentista @2026-12-26 14:00"],
      ["it", "Cena dopodomani", "- [ ] Cena @2026-12-27"],
      ["pt", "Dentista amanhã às 14h", "- [ ] Dentista @2026-12-26 14:00"],
      ["pt", "Reunião daqui a 3 dias", "- [ ] Reunião @2026-12-28"],
      ["pl", "Dentysta jutro o 14:00", "- [ ] Dentysta @2026-12-26 14:00"],
      ["pl", "Raport w piątek", "- [ ] Raport @2027-01-01"],
      ["ru", "завтра в 14:00 стоматолог", "- [ ] стоматолог @2026-12-26 14:00"],
      ["ru", "Отчёт через 3 дня", "- [ ] Отчёт @2026-12-28"],
      ["tr", "Dişçi yarın saat 14", "- [ ] Dişçi @2026-12-26 14:00"],
      ["tr", "Rapor 3 gün sonra", "- [ ] Rapor @2026-12-28"],
      ["el", "Οδοντίατρος αύριο στις 14:00", "- [ ] Οδοντίατρος @2026-12-26 14:00"],
      ["el", "Αναφορά σε 3 ημέρες", "- [ ] Αναφορά @2026-12-28"],
      ["ja", "明日14時に歯医者", "- [ ] 歯医者 @2026-12-26 14:00"],
      ["ja", "来週の金曜日 会議", "- [ ] 会議 @2027-01-01"],
      ["ja", "12月31日 掃除", "- [ ] 掃除 @2026-12-31"],
      ["zh", "明天下午2点看牙医", "- [ ] 看牙医 @2026-12-26 14:00"],
      ["zh", "3天后交报告", "- [ ] 交报告 @2026-12-28"],
      ["zh", "下周五开会", "- [ ] 开会 @2027-01-01"],
    ];
    for (const [language, line, wanted] of cases) expect(read(line, language), line).toBe(wanted);
  });

  it("leaves look-alikes of the other languages alone", () => {
    const cases: [Language, string][] = [
      ["en", "open 24/7"],
      ["en", "chapter 3.1. draft"],
      ["es", "por la mañana café"],
      ["es", "el viernes pasado"],
      ["fr", "vendredi dernier"],
      ["pl", "cena 25.12 zł"],
      ["ru", "каждую пятницу"],
      ["ja", "毎週金曜日 会議"],
      ["ja", "明日香さん"],
      ["zh", "每周五开会"],
    ];
    for (const [language, line] of cases) expect(read(line, language), line).toBeNull();
  });

  it("offers nothing where it has not understood all that belongs to the time", () => {
    const cases: [Language, string][] = [
      ["de", "morgen Abend 8 Uhr Kino"],
      ["it", "domani sera alle 8 cena"],
      ["zh", "晚上12点睡觉"],
      ["de", "übernächsten Freitag"],
      ["de", "x übernächsten Freitag"],
      ["de", "nächste Woche Montag"],
      ["de", "Montag in einer Woche"],
      ["de", "nächste Woche Freitag"],
      ["zh", "下下周五开会"],
      ["tr", "haftaya cuma"],
      ["tr", "Rapor haftaya cuma"],
      ["ja", "再来週の金曜日 会議"],
      ["de", "morgen 14 bis 15 Uhr Arzt"],
      ["de", "morgen zwischen 14 und 15 Uhr"],
      ["it", "dalle 14 alle 16 riunione domani"],
      ["de", "25. Dezember Feier 9 Uhr"],
      ["pl", "w 2.5 godziny"],
      ["pl", "do 2.5 kg"],
      ["ru", "в 2.5 раза"],
      ["ru", "на 1.5 литра"],
      ["el", "το 3.5 κιλά"],
      ["el", "το 1/2 φλιτζάνι"],
      ["es", "el 1/2 taza"],
      ["en", "may 12 people"],
      ["en", "march 10 miles"],
      ["de", "morgen um 14 gestiegen"],
      ["de", "gegen 20 Euro"],
      ["de", "ab 18 Jahren"],
      ["de", "bis 20 Personen"],
      ["pl", "o 14 osób jutro"],
      ["pt", "as 14 pessoas amanhã"],
      ["ru", "в 14 лет завтра"],
      ["fr", "travail 20 heures"],
      ["es", "vuelo 10 h"],
      ["ru", "работал 8 часов"],
      ["pt", "14 horas de voo"],
      ["de", "Preis 14:30"],
      ["de", "Verhältnis 16:10"],
      ["de", "Laufzeit 12:45"],
      ["de", "Johannes 10:16"],
      ["de", "Straße des 17. Juni 135"],
      ["de", "Straße des 17. Juni"],
      ["es", "Calle 2 de Mayo 14"],
      ["it", "via 25 aprile 12"],
      ["pl", "ulica 3 maja 12"],
      ["ru", "улица 8 марта 12"],
      ["en", "Black Friday"],
      ["pt", "terça parte"],
      ["pt", "sexta edição"],
      ["ru", "окружающая среда"],
      ["el", "τρίτη φορά"],
      ["de", "Das war am Montag"],
      ["ja", "昨日14時"],
      ["zh", "每天14点"],
      ["zh", "一周五次"],
      ["zh", "第3点"],
      ["de", "Arzt (morgen)"],
      ["ja", "明日香さん 今日 会議"],
    ];
    for (const [language, line] of cases) expect(read(line, language), line).toBeNull();
  });

  it("reads a date that looks like a list number, and next week's day", () => {
    expect(read("2. Januar 2027 14:00 Arzt")).toBe("- [ ] Arzt @2027-01-02 14:00");
    expect(read("1. Zahnarzt morgen")).toBe("1. [ ] Zahnarzt @2026-12-26");
    // Monday 21 December: "next week's Friday" is not the one of this week.
    const monday = new Date(2026, 11, 21, 10, 0);
    expect(phraseTask("下周五开会", "zh", monday)?.date).toBe("2027-01-01");
    expect(phraseTask("来週の金曜日 会議", "ja", monday)?.date).toBe("2027-01-01");
    expect(phraseTask("周五开会", "zh", monday)?.date).toBe("2026-12-25");
  });

  it("skips a very long line at once", () => {
    const line = `${"a `b` [[c]] ".repeat(20000)} morgen`;
    const started = performance.now();
    expect(read(line)).toBeNull();
    expect(performance.now() - started).toBeLessThan(50);
    expect(read(`${"a".repeat(480)} morgen`)).not.toBeNull();
    expect(read(`${"a".repeat(500)} morgen`)).toBeNull();
  });
});
