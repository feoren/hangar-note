---
title: "ADR 0078: Callouts"
type: decision
status: accepted
superseded_by:
tags: [editor, markdown, ui, accessibility]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0078: Callouts

## Context
Some lines in a note are meant to stand out. Markdown has no box of its own; the text has to stay
readable in Hangar and every other program.

## Options

| Option | For | Against |
| --- | --- | --- |
| `> [!TIP]` as GitHub writes it (chosen) | a plain quote everywhere else | the mark shows there as words |
| fenced blocks (`:::tip`) | clear ends | shows as raw text elsewhere, a second syntax |

## Decision
- A quote **of the top level** whose first line is only `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`,
  `[!NOTE]` or `[!CAUTION]`. The menus write the first three; all five are shown.
- Never color alone: each kind has its own symbol and its word, in the language of the interface.
  Line, symbol and word reach 3 : 1 on every note color (`callouts.test.ts`); the text keeps the
  note's own color.
- Editor: the lines carry the color, the `>` hide with the other marks outside the line being
  edited, no vertical margins. `Enter` goes on in the box; on its empty last line it ends it and
  leaves an empty line, so what follows is not read as part of the quote.
- Preview and print draw the same box. Export writes the Markdown as it is.
- Inserted by `/` and the command search, around the cursor's line or the selection; never into a
  table, code or another box. Shared and locked notes show and take them like any Markdown.

## Consequences
- No new command, format or permission; `callouts.ts` holds the one rule for editor and preview.
