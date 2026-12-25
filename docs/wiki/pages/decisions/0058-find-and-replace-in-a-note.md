---
title: "ADR 0058: Find and replace in the open note"
type: decision
status: accepted
superseded_by:
tags: [notes, editor, ui, accessibility, security]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0058: Find and replace in the open note

## Context
The search of the notes area finds notes, not a place in a long one. `Ctrl+F` and `F3` did nothing
in a release build (only the WebView's own search was held back), `Ctrl+H` was free.

## Options
| Option | For | Against |
| --- | --- | --- |
| The WebView's search | no code | finds the whole window, not text out of sight, no replacing |
| `@codemirror/search` | maintained, MIT | no count of the places, patterns and a panel to hide, keys of its own, matches parts of a character's cluster |
| Own search on CodeMirror (chosen) | the count, our texts and keys, no dependency | own code to keep |

## Decision
- **One bar in the editor** (`editorFind.ts`, places from `noteSearch.ts`), so private, shared and
  locked notes have it in every window. Plain text, no patterns. "Replace all" is one step of undo.
- **Focus rule for the keys** (`findKeys.ts`): they count in the note (text, bar, header, chat) or
  with the focus nowhere. In the list, a search field or a dialog they stay without effect. The app
  menu reaches the note that shows, a shared or locked one too.
- **The focus is never put into the text by itself.** A note changed outside is changed in place
  (`update`), so the bar, its fields and the focus stay and the places are counted again. Another
  note (`load`) closes the bar and leaves the focus out of the text, or typing would go on in it.
- **The place gets the cursor at its end, no selection:** a selection would open the format bar and
  narrow the question of an AI chat (ADR 0050). Hidden marks (ADR 0040) show around it.
- **`Ctrl+Z` in the bar** takes back the bar's own replacements only, and only until the text
  changes in another way; after that it belongs to the field.
- **Whole characters:** a place starts and ends at a grapheme boundary, so neither an accent, nor a
  skin tone, nor half a flag is cut off. `Intl.Segmenter` looks only at the stretch around a doubtful
  place. Letters in one piece and in two (NFC, NFD) find each other; places keep the note's own
  positions, the note itself is never normalized.
- **Read only, or an open proposal of the AI:** searching stays, replacing is hidden.
- **Locked notes** (ADR 0053): the fields have no spell check and no autofill, copying from them
  goes through the backend as from the text, and the bar and its last words live in the editor's
  memory only, gone with the cover.

## Consequences
- A change outside is applied in place, and the undo history starts empty after it, now in the
  sticky notes too. Kept, older steps lose their places inside the changed range: an undo put old
  words into the middle of what was written elsewhere, and the result was saved.
- Limits: accents are part of the letter ("u" does not find "ü"), and characters that Unicode calls
  alike without composing them (the Angstrom sign and "Å") stay different.
- 1 MB of text is searched in a few milliseconds, or some tens where most characters are clusters
  (see Evidence).

## Evidence
Own measurement, 2026-12-25, Windows 11, Node, best of five runs of `findAll` over 1 MB.

| Text | Places | Time |
| --- | --- | --- |
| Plain English | 29,412 | 1.6 ms |
| Japanese | 76,924 | 36 ms |
| Accents in two pieces, a search for "e" | 153,848 | 66 ms |
| Nothing but joined emoji, none matching | 0 | 534 ms |
