---
title: "ADR 0047: Calculations in a note"
type: decision
status: accepted
superseded_by:
tags: [editor, calculation, i18n, accessibility]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0047: Calculations in a note

## Context
The owner wants a note to work out a sum that ends with `=`, without the file changing unless the
result is taken. A wrong number is worse than none: notes hold rent, prices and splits.

## Options
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A maths library (for example mathjs) | many functions | large, evaluates its own language, floating point by default |
| `eval` or `Function` on the text | tiny | runs whatever a note holds; refused |
| A small parser with exact rationals on BigInt (chosen) | exact, bounded, no dependency | only what it implements |

## Decision
- **Where:** `src/calc.ts` (pure, tested) reads one line; `src/editorCalc.ts` draws the result pale
  behind the line, for the lines in view only. Tab takes it when the cursor stands behind the `=`,
  a click takes it too; otherwise Tab indents lists as before. Read only, code and links show
  nothing. Screen readers hear the result once typing rests behind it.
- **What counts:** the line ends with `=`. The sum is the last stretch of numbers, operators
  (`+ - * / × ÷ · ^`), brackets, `%` and currency signs; words may stand before it, after Markdown
  marks. It needs at least one operator.
- **More signs:** `•`, `∙`, `⋅` and `✕` multiply between two numbers, U+2215 divides. A colon
  divides and the dashes U+2013 and U+2014 subtract when a space stands on both sides, so `10:30`
  stays a time.
- **Never only the tail:** nothing shows when the text dropped before the sum holds a number or
  `%` with just a sign or up to two words after it (`3 times 4 + 1`, `10% of 200 + 5`,
  `1, 5 + 2`), or a root sign or function name right before it (`sqrt (9) + 1`). A bracketed
  remark without a number stays allowed (`Rent (warm) 3 * 450`). Root words are those of the
  twelve languages, as whole words except in Japanese and Chinese.
- **Numbered labels:** when the first operator is `:`, U+2013, U+2014, U+2212, `•`, `∙`, `✕`, `⋅`
  or `·` and a word without a colon stands right before the sum, the sign separates a label
  (`Invoice 12 : 3 * 450`, `Item 3 · 4 * 5`) and nothing shows. The hyphen and `/` are not part of
  this rule: `Rest 100 - 20` stays a sum. Known limit: `January 2026 - 3 * 450 =` shows 676,
  because that hyphen cannot be told from a minus.
- **Emphasis:** `*` glued to a word or its colon (`**Rent:** 3 * 450`) is no times sign. Glued to a currency word
  (`100 EUR*3 =`) nothing shows; with a space it does.
- **Percent:** `200 + 19 %` adds 19 percent of what stands left of it; `19 % * 200` is 38.
- **Numbers:** comma or point as the decimal sign; groups by the other one, an apostrophe or a
  non-breaking space, in threes. One sum has one format. A single separator before exactly three
  digits (`1.234`, `1,500`) is read only when another number of the same sum settles what it is;
  otherwise nothing shows. The UI language never settles it: a wrong guess is a factor of 1000.
- **Result:** written in the sum's format, else with the decimal sign of the UI language, without
  adding groups. It keeps at least as many decimals as the sum wrote and shows at most ten. Money
  is rounded half away from zero to two places and shows both or none (`3 €`, `3,00 €`). A
  currency sign keeps its side; two different ones give nothing.
- **Nothing shown** also for: a division by zero, a number glued to a word, a time (`10:00 - 2`), a
  date or ID (three numbers joined by `-` or `/`), a dash after words (`Rent - 3 * 450`), `3 x 4`,
  a line over 1000 characters, a sum over 200, a number over 30 digits, more than 20 brackets
  deep, exponents beyond 100 or values beyond 400 bits.

## Consequences
- `Rent: 3 * 1.500 =` shows nothing; `3 * 1.500,00 =` does.
- A number in a label hides the result too (`Invoice 2026: 3 * 450 =`): silence over a guess.
- Functions, variables, units and `x` as a times sign are not supported.

## Evidence
`src/calc.test.ts`, `src/editorCalc.test.ts`.
