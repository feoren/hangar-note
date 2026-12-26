---
title: "ADR 0070: Questions over all private notes"
type: decision
status: accepted
superseded_by:
tags: [notes, ai, search, security, privacy]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0070: Questions over all private notes

## Context
The person wants to ask one question over all notes and get an answer with links to the places it
comes from. What goes to a provider must be visible before it goes. The chat of
[[0050-ai-chat-in-a-note]] and [[0056-chat-models-and-levels]] already reaches the models through
Hangar, with consent per provider and destination.

## Options
| Option | For | Against |
| --- | --- | --- |
| Local word search chooses passages, then one chat run (chosen) | no new dependency, explainable, shown in full before sending | finds words, not meaning |
| Embeddings and a vector index | finds meaning | a model to ship or call (every note leaves once), an index of note content on disk |
| Let the model search with tools | fewer passages sent at once | what leaves is not known before; note text could steer the tool calls |

## Decision
- **Selection on this computer** (`note_ask`): a pure ranking over words, titles, nearness and
  age. No index is kept. Umlauts and accents fold, Japanese and Chinese count by pairs of
  characters. Weaker than the word itself count another ending of it (a shared beginning) and, for
  a long word of the question, a part of it standing by itself ("Zahnarzt" of "Zahnarzttermin").
  Words of asking in the app's languages choose nothing. At most 8 notes, 3,000 characters a note
  and 24,000 in all (2,000 and 8,000 for a model whose context length Hangar does not check). A
  note that fits goes whole; of a longer one the matching paragraphs, its start where the title
  matches, and the paragraphs around them until the room is used.
- **Two steps, one backend.** `ask_prepare` chooses, builds the messages and keeps them; the window
  shows exactly those messages. `ask_start` sends the kept ones only, under the token of the latest
  preview, and only while every note in them, earlier turns included, is unchanged and still
  allowed. Otherwise nothing is sent and the preview is made anew. The window never hands in text
  other than the question.
- **What each side enforces.** The backend enforces that only what it prepared is sent, once. That
  the person saw it and pressed the button is enforced by the window.
- **Consent** as in the chat, per provider and destination. A model outside this computer gets
  nothing without the button under the shown passages; there is no "do not ask again" for it. A
  model on this computer gets the selection at once, shown beside the answer. A preview made anew
  always waits for the button, also one made because the model was changed. The window sends only
  while the model in use is the one the preview was made for.
- **Left out:** locked notes (they lie outside the scopes searched, also while open), the trash,
  archived notes unless asked for, images with their description, the content of attached files (the
  name stays), file paths. **Shared and team notes are left out entirely.** The chat lets one open
  shared note go to a model on this computer; here the notes would be picked for the person, many
  at once, and their text is readable only while a vault is open. Excluding them is the narrower
  rule, and the page says so.
- **Untrusted text.** Passages stand between lines with a mark that is new for every question; the
  model has no tools, and an answer changes no note. The answer is shown as plain text. Only numbers
  of sources that were sent become buttons. A note made from an answer is made by a click only.
- **History** lives in memory: at most 6 turns, only for the same destination, without passages of
  their own. A turn carries the notes of the turns it was sent with, so it goes along only while
  all of them are unchanged and none is left out. Nothing of question, selection or answer is
  written to disk or to a log; `chat.json` keeps the model and the consent as for the chat.
- **A note locked or deleted afterwards** is looked for when the page or the notes change. A
  locked one empties the page and the typed question, since an answer may quote it; one in the
  trash loses its passages and title. A locked note cannot be told from one deleted for good, so
  both empty the page.

## Consequences
- Commands `ask_prepare`, `ask_exclude`, `ask_start`, `ask_reset`, for the notes area only and not
  while it shows locked notes. Runs use the chat's `chat_next`, `chat_cancel` and `chat_consent`.
- A question uses the one run of its window and counts against Hangar's limits for chat starts.
- Hangar names no context length per model, so the limit of the sent text is our own. A model that
  cannot take it answers `too-long`, which the page explains.
- Pictures are found by reading the Markdown twice, once counting every bracket and once passing
  over escapes, code spans, quoted titles and `<addresses>`; the longer picture goes. This is no
  full Markdown parser. Known limits, where a description or an address may stay in the text:
  pictures written in HTML other than `<img>`; a definition behind a numbered list mark; a code
  span or quoted title that runs over a line break and holds a bracket; a quoted `>` further than
  4,096 bytes into an `<img>`; the short form `![text]` with a description over 999 characters.
  An address of the app's own images goes in every case.
- Words the notes do not use are not found. Embeddings on this computer could be added behind the
  same preview.
