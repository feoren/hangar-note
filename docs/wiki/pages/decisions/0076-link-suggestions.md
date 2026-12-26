---
title: "ADR 0076: Suggesting links"
type: decision
status: accepted
superseded_by:
tags: [notes, links, ui]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0076: Suggesting links

## Context
A note often names another note without linking it. The hint must be quiet, and a wrong one is
worse than a missing one.

## Options

| Question | Option | For | Against |
| --- | --- | --- | --- |
| Where to look | the lines in sight, against an index of titles (chosen) | cost does not grow with the text | nothing lists all suggestions of a note |
| Where to look | the whole note in the backend | one place | a command per keystroke, places to keep in step |
| The mark | fine dotted line, a box on hover or by key (chosen) | nothing opens by itself | found by looking |
| The mark | a box at the cursor | easy to find | pops up while writing |

## Decision
- **Titles:** every private note's title as `note_titles` gives it; locked, shared and deleted
  notes are not in it. Left out: a title two notes share, the open note's, under four characters
  (two in Han, kana, hangul), without a letter, an untitled note's, a short list of common words,
  and the ones refused.
- **Matching:** whole words, any case, longest title first. Where script is written without
  spaces, `Intl.Segmenter` says where words end. Never in code, headings, links, `[[...]]`, tags
  or addresses.
- **Quiet:** nothing on the line being typed until the cursor leaves it. Rest the pointer, or
  `Alt+Shift+Enter`, for the box; `Alt+Enter` links at once, as it opens a link elsewhere. The
  brackets go around the words as written.
- **Only the notes area's editor.** Sticky, locked and shared notes offer nothing.
- **Settings:** `linkHints` (on) and `ignoredLinkTitles` (at most 500) in `settings.json`, the
  list changed only by its own commands.

## Consequences
- Commands `ignore_link_title` and `reset_ignored_links`, for the notes area only.
- `src/linkSuggest.ts` (pure), `src/editorLinkSuggest.ts`. A test bounds 5000 titles.
