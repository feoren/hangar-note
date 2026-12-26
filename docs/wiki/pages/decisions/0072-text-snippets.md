---
title: "ADR 0072: Text snippets after a semicolon"
type: decision
status: accepted
superseded_by:
tags: [editor, snippets, settings]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0072: Text snippets after a semicolon

## Context
Texts such as a greeting or an address are typed again and again.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Start | `;` at the start of a word, confirmed with Enter or Tab (chosen) | nothing changes by itself, same list as "/" | one more key |
| Start | replace on space | fastest | rewrites text unasked |
| Store | `snippets.json` of Hangar Note (chosen) | Hangar's files stay as they are | per computer |
| Store | a note | synced with the notes | a format inside user text, easy to break |
| Shared and locked notes | offered there too (chosen) | writing is writing; the person sees the text and confirms | a snippet may carry private text into a shared note |

## Decision
- Up to 100 snippets, a key of up to 32 letters, digits, `_` and `-`, unique without regard to
  case, a text of up to 10,000 characters. Placeholders `{{date}}`, `{{time}}`, `{{cursor}}`.
- Unlike the "/" menu, the list comes only from the first character of a key on: a `;` alone at a
  line's end is punctuation, and Enter after it makes a new line. The full width `；` starts
  nothing.
- The list is offered only after `;` at a line start or a blank, never in code, links, addresses or
  HTML, never while an input method composes. Escape keeps what was typed; one undo brings it back.
- Shared and locked notes get the list too: nothing is written without the choice, and the list
  shows the start of each text. Their windows may only read the list, changing belongs to the
  notes area.
- The file follows `searches.json`: read, modify, write under its lock; unknown fields are written
  back, a newer version is only read, a broken file is set aside before the next write.
- Delete has "Undo" while the app runs; a key taken meanwhile is refused.
