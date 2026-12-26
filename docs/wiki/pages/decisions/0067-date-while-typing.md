---
title: "ADR 0067: A date is recognized while typing"
type: decision
status: accepted
superseded_by:
tags: [tasks, reminders, editor, i18n, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0067: A date is recognized while typing

## Context
A task with a due date and a reminder needed the syntax `- [ ] ... @YYYY-MM-DD HH:MM`
([[0036-task-due-dates]]). People write "tomorrow 2 pm dentist".

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| When | a hint while typing, Tab takes it (chosen) | nothing changes without a key | one more meaning of Tab |
| When | replace automatically | no key | a wrong guess changes text behind the person's back |
| Parser | a small pure module with word lists for the 12 languages (chosen) | no dependency, predictable, testable | the lists are ours to keep |
| Parser | a natural language date library | more forms | size, uneven languages, guesses too much |

## Decision
- `src/dateWords.ts` turns the cursor's line into the task line in the existing format. The
  language is the one of the interface. A wrong day, a wrong time or a mangled text is a fault;
  an offer with the right day that nobody wants is none, as only Tab takes it.
  - No offer without a day it understands. A time alone is never "today".
  - The phrase is one day and at most one time, side by side, at the start or the end of the
    line.
  - Nothing half is left at the cut: with a preposition, particle, number or time of day in
    front of the phrase, nothing is offered. A preposition after it leads on to its words ("mit
    Anna"), unless a number or a time of day follows. Japanese, Chinese and Turkish, whose
    particles come behind, stay strict; in Japanese and Chinese a space sets the day apart.
  - A lone hour in the middle of a line counts only right after the day and after a word that
    means a time and nothing else (es "a las", it "alle", pt "às", tr "saat", el "στις", en
    "at"), and not before a unit, a half hour, a range or a time of day. It is read on a 24 hour
    clock from 7. German "um", Polish "o" and Russian "в" also measure ("um 14 gestiegen"), so
    there the unit or "godz." is needed.
  - A bare weekday in front counts in a line of at most five words that is no sentence about it
    ("is", "was"). In Chinese, "today" counts only with a time or a space.
  - No past days, versions, prices, amounts, holidays named after a weekday, streets, code,
    links, headings, quotes or tables, no line that already has a date and none over 500
    characters.
  - A weekday beside a date belongs to it ("Mon Jan 11", "1月11日(月)"): the date counts and the
    weekday goes; when they name different days there is no offer.
  - A short weekday ("Mo", "пн") and an ambiguous one (pt "quinta", el "Τρίτη", ru "среда", tr
    "pazar") are a day beside a date or a clear time only. German, English, Turkish and Greek
    short forms need their capital, as several are words of the language.
  - A word of a deadline goes with the day ("by", "μέχρι", "cumaya kadar", "金曜日まで",
    "周五之前"); Turkish "kadar" and Japanese "まで" only at the end of the line.
  `src/dateWords.corpus.test.ts` holds everyday lines of all 12 languages against it.
- The hint sits at the end of the line, only with the cursor there. Tab takes it as one undo
  step, Escape hides it for that line. It is off while an input method composes, in read-only
  notes, with a selection or an open suggestion list.
- Order of Tab: suggestion list, calculation, table cell, this hint, list indent.
- Shared and locked notes have no hint: they have no reminders.
- Screen readers hear the hint through a status region.
