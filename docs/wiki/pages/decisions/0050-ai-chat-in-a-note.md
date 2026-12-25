---
title: "ADR 0050: A chat with an AI in the open note"
type: decision
status: accepted
superseded_by:
tags: [hangar, models, ai, ui, security, privacy]
sources: []
created: 2026-12-24
updated: 2026-12-25
---

# ADR 0050: A chat with an AI in the open note

## Context

The person asked for a chat at the foot of the open note that works together with Hangar only,
takes the smallest model of each cloud provider and writes live into the note. Hangar already
knows the local model servers and holds the cloud keys, and serves it through four routes of its
channel (Hangar's ADR 0052): `chat/models`, `chat/start`, `chat/next` (long poll) and
`chat/cancel`, with the sign-in and server proof of `sessions` ([[0020-send-to-hangar]]).

Amended by [[0056-every-model-in-the-chat]]: every model Hangar reaches is offered, with thinking levels.
The rules below on what may leave the computer hold unchanged.

## Options

- Hangar Note calls the models itself: a second place for keys and addresses.
- The answer is typed into the document as it comes: autosave would write half a text to the file,
  and taking it back would be many steps.
- The answer is a preview over the unchanged document, kept as one edit: chosen.

## Decision

**Layers.** `to_hangar/chat.rs` is the client of the four routes; `note_chat/` of the core holds
the prompt, the reading of answers, the rules on what may be sent and the run of each window;
`src-tauri/src/chat.rs` names the note from the calling window; `chatController.ts` is the course
in the window, `editorChat.ts` the preview. No command writes a note.

**The note stays as it is until "Keep".** The editor shows old lines struck through and new ones
below them, and is locked. Nothing reaches the saver, so closing the window, switching the note,
the trash, quitting and a crash of either app leave the file as it was. Any other change of the
document drops the proposal and ends the run. "Keep" is one change with its own step in the undo
history. A follow-up while a proposal is open refines the proposal; it is still compared with the
note. Turning on the preview closes the panel. A switch of desktop sets ([[0048-desk-sets]]) acts
like closing: an open proposal or run of a note that goes with the old set is discarded.

**Answer format.** The model answers either `<note>` new text `</note>` (with a selection:
`<selection>`) and one sentence, or plain text. Thinking blocks and a code fence around everything
are removed. Only a finished answer with its closing tag proposes anything: an answer cut at the
length limit, cancelled or failed never does, and one that failed after text had come is named
incomplete. Whatever is unclear is shown in the chat. A proposal that lacks images, links, task
boxes or ticks of the note says so before "Keep".

**The note is foreign content.** It stands between markers in the last message with the
instruction not to follow it; whatever a model answers is only ever set as text, and it can start
nothing: there are no tools, and the only effect is a proposal the person keeps.

**What leaves the computer.**

- The model list is read anew right before every send, and `place` and `network` are taken from
  that answer: a model's id stays when its server moves to another computer. Neither is stored
  with the id, only the opaque `target` of the model chosen last (ADR 0056). The window sends the `target` it showed; when the fresh list names another one,
  nothing is sent, and Hangar refuses a start whose target no longer fits (`target-changed`).
- Before the first note goes to a cloud provider, or to a server on another computer, the person
  is asked once, by name: per cloud provider, and per server and target on another computer. Such a server may also be
  one on the internet, reached over plain HTTP, so no text promises the own network. A window
  can give only the consent its last start asked for, once, and the settings withdraw all of
  them. The history goes only to the destination it was held with. A server on `127.0.0.1` counts
  as this computer although it can forward a text itself; Hangar Note cannot see that. The
  consents and the model chosen last are in
  `chat.json` of the data folder; no text, question or answer is stored or logged. The history
  lives in memory while the note is open.
- Without a choice the default is a model on this computer, never one elsewhere. When the model
  in use goes, a model on this computer takes its place or none; one that is missing only for a
  moment comes back ([[0056-every-model-in-the-chat]]).
- Shared and team notes go to models on this computer only: they lie encrypted in their
  repository, and sending them out would undo that.
- Model names may come from foreign servers: invisible and direction characters are removed, the
  length is capped, and they are shown as text.

**Runs.** Every start carries a mark the window counts up. A stop, a newer start and the end of
the window make it dead, also before the run is known: a start that has not sent its request to
Hangar yet sends nothing afterwards, a run that began anyway is cancelled, and no run of one note
answers for another. A window that goes or loads its page anew begins its marks afresh, so they
do not depend on the clock. Residual risk: which window asked is noted when the command starts to
run, not when it arrives, so a window that closes in between may still get a run nobody reads. The
text goes only to the destination that was confirmed, and Hangar ends an unpolled run after 30 s.

**What waits stays in sight.** A run, a question or a proposal keeps the panel there when the note
stops offering the chat (Hangar gone, the note read only). A failed look for Hangar changes
nothing. A shared sticky note whose vault locks lets go of the chat with the text.

**Windows.** The commands `chat_*` are granted to the notes area, sticky notes and shared sticky
notes, not to the quick search. A sticky note names no note; the backend takes it from the
window. No window sees a run id or a path. A destroyed window's run is cancelled.

**Busy.** `busy` is told to the person and never retried on its own.

**Without Hangar.** The button shows only while Hangar is installed. While Hangar does not run the
panel offers "Start Hangar" ([[0013-hangar-family]]); an older Hangar answers `unknown-route` and
is named as such.

**Keys.** `Ctrl+Shift+A` opens and closes the panel; `Escape` stops the run, then closes; a
proposal is never thrown away by a key.

## Consequences

- The proposal's new lines are shown as plain lines (tasks and headings recognised), not with the
  editor's full Markdown marking.
- A model that ignores the format gives a chat answer instead of a change.
