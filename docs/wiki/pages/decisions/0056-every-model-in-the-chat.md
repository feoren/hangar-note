---
title: "ADR 0056: Every model and its thinking levels in the chat"
type: decision
status: accepted
superseded_by:
tags: [hangar, models, ai, security, privacy]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0056: Every model and its thinking levels in the chat

## Context
The chat of [[0050-ai-chat-in-a-note]] offered only the smallest model of each cloud provider. The
person asked for every model Hangar reaches, for the levels low to max, and to see a provider that
is not ready yet. Hangar adds the route `chat/catalog` for this and an optional `effort` to
`chat/start`; both come with Hangar 0.25.0. `chat/models` stays for older versions.

## Options
| Option | For | Against |
| --- | --- | --- |
| Fixed list of models and levels in Hangar Note | works at once | outdated soon, no knowledge of keys or sign-ins |
| More fields in `chat/models` | one route | its limit of 100 models, older versions show a long flat list |
| A second route, the old one as fallback (chosen) | additive on both sides | two readers of nearly the same answer |

## Decision
- **`chat/catalog` first, every time.** Only a proven 404 `unknown-route` leads to `chat/models`, in
  the same call. The result is not remembered, since Hangar may be updated while Hangar Note runs.
  Any other failure is shown as before and never covered by the older list.
- **Fallback form.** `chat/models` names no providers. They are made from `source` and `place` of
  its models, all `ready`, every model `recommended` and without levels, so the window knows one form.
- **Checked whole.** At most 512 KiB for this route only, 500 models and 100 providers. The size is
  checked once the answer is read; the reading itself is bounded by the channel's 4 MiB. An unknown
  `state`, a model whose provider is not listed or has another `place`, a missing `target` or a
  `defaultEffort` outside `efforts` refuses the answer. A provider of another place is refused because
  the window would show a cloud model among those that stay on the computer.
- **One name for a cloud provider.** The window shows the provider's `name`, the consent is kept under
  the model's `source`. For `cloud` both must be equal once cleaned of invisible characters, or the
  answer is refused; else a consent for one provider could serve another one shown to the person.
- **No model of a provider that cannot serve a note.** Models below a provider in the state
  `unsupported` or `notInstalled` are checked, then left out: they are neither shown nor started.
  `ready`, `signIn`, `checking` and `notRunning` keep theirs. The provider itself stays listed.
- **Levels** are `low`, `medium`, `high`, `xhigh`, `max`. Unknown ones are left out, so a later Hangar
  can add some. Gaps, a single level and a missing `defaultEffort` are valid.
- **A level is sent only if the list read right before the send names it for that model.** Otherwise
  the field is left out and the provider's default applies: an older Hangar refuses unknown fields.
- **Nothing else changes about what may leave.** The comparison of the target, the consent per
  provider, shared notes only to models on this computer and no model elsewhere without a choice stay
  as in ADR 0050. A level or a recommendation chooses no model.
- **`chat.json`** also keeps the level last sent per model, at most 32, the oldest dropped first.
  The provider's default as a choice removes the entry. An entry that is not understood is skipped and
  does not cost the consents beside it. A level the model does not take now is kept, not shown.
- **A choice of a model is a choice of a place.** An id stays when its server moves. When a list
  read anew gives the model in use another destination that is not this computer, the choice is
  undone and the person is told; nothing is sent until a model is chosen again, and no other one
  steps in. A move back to this computer keeps the choice.
- **The same after a restart.** `chat.json` keeps the `target` of the model chosen last. A model
  elsewhere is chosen by itself only while its `target` is that one; without it, as in files of
  older versions, only a model on this computer is.
- **A consent is stored once its start went out.** Until then it is in memory, holds for the next
  start of that window only, and goes with a stop, a closed panel or a closed window, when the
  question does not go out (the note could not be saved), and when all consents are reset.
- **A model that is missing for a moment comes back.** While Hangar still checks its providers
  (`complete: false`) no other model steps in for the one in use, and it is taken up again once it
  is listed with the same `target`; with another one the person chooses anew. When a complete list
  lacks it and a model on this computer stepped in, that one stays: the destination must not change
  from this computer to the internet while the person writes.
- **The chat's area is darker than the note** by `--number-shade`, the share of black of the line
  number column in each color mode; the card with the question keeps the note's own color.
- **"Server on this computer", not "runs on this computer".** A server on `127.0.0.1` can forward a
  text itself, which Hangar Note cannot see. The button names the place of every model elsewhere in
  words that are never cut; the model's name gives way first.
- **No time limit of its own for a run.** High levels think for minutes without a word. An empty
  piece counts as a sign of life; only the single requests have a limit. Hangar ends a run after 5
  minutes without a sign of life and after 30 minutes in all.

## Consequences
- A consent holds per provider. One given to OpenRouter while a single small model was offered now
  covers all of its models; the settings withdraw it.
- With an older Hangar each look at the list costs one more exchange on the loopback.
- Ids of derived providers hold only for that answer; nothing is stored under them.
- A provider that is not ready is listed without its reason beyond `state`.
- `truncated` can be true with the catalog; Hangar drops models that are not recommended first.

## Evidence
- Tests in `crates/hangar-note-core/src/note_chat/tests.rs` against a server that plays Hangar's
  routes (2026-12-25, Windows 11): the form for the window, broken answers, the limits, the fallback
  and what does not fall back, levels sent and left out, the file, a run without text.

> [!question] Unverified
> Not yet tried against a Hangar that has `chat/catalog`; none was released on this date.
