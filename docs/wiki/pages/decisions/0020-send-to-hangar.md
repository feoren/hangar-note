---
title: "ADR 0020: Sending a note to a running agent session in Hangar"
type: decision
status: accepted
superseded_by:
tags: [hangar, channel, ipc, security, capabilities, ui, i18n]
sources: []
created: 2026-11-30
updated: 2026-11-30
---

# ADR 0020: Sending a note to a running agent session in Hangar

## Context
Phase 2 of the Hangar family turns the local channel around: Hangar serves a channel of its own
and Hangar Note is the client. The contract is [[local-channel]], section "Hangar's side
(phase 2)" with "As Hangar built it" (Hangar's ADR 0035, built on 2026-11-29). Hangar Note shows
Hangar's running agent sessions next to a note and sends the note's text into one of them, where
it **always** becomes a waiting card that the person pastes with one click; never Enter, never an
automatic paste. Detection of Hangar follows [[0013-hangar-family]] (`install.json` tells
"installed", only a proven hello on the port of `endpoint.json` tells "running with a channel").

What shapes the client: any program of the same user can read Hangar's `endpoint.json` and can
bind a port left behind by a crashed Hangar. So nothing but a nonce may go out before Hangar has
proven itself, every answer counts only with its proof, and the window must not learn a path or
a token. A note's text is content of the same weight as the notes themselves: never logged, never
cut.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Transport | a second HTTP client (hyper, ureq) | general | a new dependency for three routes; its keep-alive and buffering are not the contract's "one exchange, one connection" |
| | the proven exchange Hangar Note already has (`channel::exchange`, used by the Hangar Drive client), with Hangar's label (chosen) | the same hello, nonce, proof, wiping reader and limits on both directions; no new dependency | none found |
| Too long | cut to 8000 characters | always sends | a cut instruction to an agent can mean something else (refused in the contract, "no silent shortening") |
| | count as Hangar counts (its `clean_message` ported) and say "too long" before sending (chosen) | the person decides; nothing is sent that Hangar would refuse | a port of Hangar's rule that must follow a change there |
| Waiting state | ask Hangar about each card | exact | no such route in the contract |
| | remember the card's ID and run, clear it on `send-settled` (chosen) | follows the contract's event | a card of a Hangar that quit stays "waiting" until the poll notices (below) |
| Polling `events` | always while Hangar runs | simple | holds one of Hangar's four long polls and a thread for nothing |
| | only while a send of its own waits, or while the notes area is shown and a window read the sessions in the last 60 s (chosen) | within the contract's bound ("only while the notes area is shown or a send of its own waits"), mostly no poll at all | a dialog in a sticky note while the notes area is hidden shows the list as it was when it opened |
| Note of a sticky note | the window names it | one command | a compromised sticky view could send any note |
| | from the window's label (chosen), as `write_sticky` | a sticky note sends only its own note | two send commands |

## Decision

### Core (`crates/hangar-note-core/src/to_hangar/`)
- **`client.rs`.** Hangar's folder is `com.feoren.hangar` below the user's local data folder
  (`family::FamilyApp::Hangar`); a debug build may name another one in `HANGAR_NOTE_HANGAR_DIR`
  (absolute, on a local drive), for a check against a preview build of Hangar or a test server.
  `endpoint.json` is read with the checks of Hangar Note's own file (`channel::read_endpoint`: at
  most 4 KiB, never through a link, version 1, two different tokens of 64 lowercase hex digits)
  and a port of 0 is refused; it is only read. Every call is one `channel::exchange` with
  `proof::key_with_label(APP_KEY_LABEL, token)`: the hello with a fresh nonce and neither token nor
  body, then on the same connection one request with a new nonce and `Authorization: Bearer`.
  Not proven (a squatter, a closed connection after the hello) means "not reachable"; a proven
  hello and an unproven answer means "not delivered".
- **Answers, checked whole** (`parse_sessions`, `parse_sent`, `parse_events`): `version` 1;
  `id`, `session` and a card's `id` are JSON numbers, non-negative integers up to 2^53 - 1 (a float,
  a string or a larger number is `invalid`); `sessions` at most 200 entries, each ID once,
  `instance` 16 lowercase hex digits, `kind` `agent` or `shell`, `state` one of `working`,
  `waiting`, `idle`, `starting`, `active` a boolean, `title`, `folder`, `program` strings. Any
  breach refuses the whole answer. Unknown fields are ignored (additive). `send` counts only with
  `ok: true`, `waiting: true` and an ID. `events` is `{ version, reset: true }` or
  `{ version, cursor, events }`; the cursor is opaque (sent back unchanged), only checked to be 1 to
  64 printable ASCII characters; events of an unknown kind are skipped, a `send-settled` without a
  valid `id` or with an `outcome` other than `pasted` or `discarded` refuses the answer.
- **Error codes** (`client::ErrorCode`): `unknown-session` (404), `ended` (409), `too-large` (413),
  `invalid` (400), `queue-full` (429), `busy` (503), `bad-request` (400), each only with its status;
  anything else is `Other`.
- **`folder`** is checked as a `--folder` and a project folder are (`checked_folder`: absolute,
  `settings::valid_project`, a drive letter not mapped to a share). A session whose folder breaks
  the rule stays, without a folder; the window only ever gets the folder's last part.
- **`text.rs`.** The text goes out as stored. It is counted after Hangar's cleaning
  (`partners::clean_message`, ported: CRLF and U+2028/U+2029 as one line break, every control
  character but newline and tab and Hangar's list of invisible characters removed, trimmed):
  empty is "empty", more than 8000 characters is "too long" with the count, a line that starts
  with `[Message from ` (any case) is refused as Hangar refuses it. A body over Hangar's 64 KiB is
  "too long" as well, before anything is sent. `source` is the note's title by the title rule
  (`notes::validate_title`); an untitled note sends none.
- **`link.rs`** (`HangarLink`): `sessions` reads anew at most every 250 ms (a second call inside
  it gets the same answer), keeps the list with its `instance`, and gives the window the agent
  sessions only, the active ones first, otherwise in Hangar's order: ID, title and program as
  plain text (control characters dropped, at most 200 characters), the folder's last part,
  state, active. Control characters and the invisible characters of Hangar's list are dropped
  from title and program, the marks of the writing direction (U+202A to U+202E, U+2066 to U+2069)
  among them, so a title cannot read as another (security review H1). `send` takes at most one send per window and second, sends to a session of the
  last list only (one more read before it counts as gone), never to a shell (refused before
  anything goes out), and on a proven `waiting` remembers card, run and note.
- **The poll thread** (`hangar-events`, one per app): polls only while a send of its own waits,
  or while the notes area is shown and a window read the sessions in the last 60 s; otherwise it
  looks once a second whether it should, at no cost to Hangar. One poll at a time with
  `waitMs` 25000 and a read time of 32 s; every round lasts at least 250 ms. A run starts with a
  poll with `waitMs` 0 that only takes the cursor, then reads `sessions`; only then the long poll
  follows, always with a cursor (amended 2026-11-30, [[0022-team-vaults]]: Hangar's cursorless poll
  swallowed changes during its wait). `reset: true` drops the cursor and starts a new run; a new
  `instance` drops the cards of the run before. `send-settled` clears
  the card of this run. After a failed poll it waits at least 5 s (`MIN_FAILURE_PAUSE`). Two
  failed polls in a row that found no Hangar at all (no endpoint, nobody listening, no proof): its
  cards are gone with it (Hangar keeps them in memory only, ADR 0035), no note waits any more.
  Quitting cancels the open poll, and the read of the sessions before it, through its
  `StreamSlot` (security review N1) and joins the thread.
- **Memory and logs:** the token and the key in `Zeroizing`, never in `Debug` or an error; the
  body of `send` is built in a buffer of its final size and wiped (`channel::to_json_wiped`); the
  text is never logged, a failed poll logs its kind only.

### App (`src-tauri`)
- `src-tauri/src/hangar.rs` starts the link and turns its news into two events without payload:
  `hangar-sessions-changed` and `hangar-waiting-changed`; "the notes area is shown" is its window
  visible and not minimized.
- Commands (`src-tauri/src/commands.rs`), each checking the calling window:
  `hangar_installed` and `hangar_sessions` (notes area and sticky notes), `send_note_to_hangar`
  (notes area only, `folder` and `id`), `send_sticky_to_hangar` (sticky notes only; the note comes
  from the window's label), `hangar_waiting` (the notes area gets every waiting note, a sticky note
  its own at most). The saved text and title are read by the backend; no command takes text, and
  none answers with a path or a token. Failures of Hangar are part of the answer
  (`{ status }`, `{ result }`), not errors. Capabilities: `hub.json` and `note.json` each get their
  own send command and the three reading ones; `search.json` nothing
  (`src/securityConfig.test.ts`).
- Answers for the window: `SessionsView` `ok` with the sessions, `not-installed`,
  `unreachable` (not running, no channel, or no proof), `busy`, `not-delivered`, `refused`;
  `SendView` `waiting`, `too-long` with `chars` and `max`, `empty`, `not-installed`,
  `unreachable`, `busy`, `not-delivered`, `gone` (ended, or a session of an earlier run),
  `queue-full`, `refused`.

### Interface
- "Send to Hangar" in the "…" menu of a note in the notes area and in the menu of a sticky note,
  shown only while Hangar is installed; also while read only (it only reads). The note is saved
  first, so the text sent is the one on disk. A note on the desktop sent from the notes area lets
  its sticky note save first (`windows::flush_sticky`, asked as "Back into the list" asks); only a
  save that failed stops the send (`not-saved`), a sticky note without a window or without an
  answer in time sends what is on disk.
- A small dialog lists the running agent sessions (title, program, the folder's last part, the
  state as a short word), the active ones first; a click sends. Hangar without a channel or with
  a wrong proof gets one calm sentence instead of the list. After a send the note shows "Waiting
  in Hangar" until the card is pasted or discarded. No shortcut; texts in all twelve languages.

## Consequences
- A note reaches an agent only through the person's click in Hangar; Hangar Note never types
  into a session.
- The count of a text follows a port of Hangar's `clean_message`; a change of that rule in Hangar
  needs the same change in `to_hangar/text.rs` (else Hangar's `too-large` still arrives as "too
  long", with Hangar Note's count).
- A card of a Hangar that quit counts as waiting until two polls found no Hangar (about 5 s plus
  one round); a Hangar that restarts within that time gives a new `instance`, which drops the old
  cards as well.
- A dialog open in a sticky note while the notes area is hidden does not follow changes of the
  sessions; a send to a session that ended meanwhile answers "gone" and the list is read again.
- No new dependency.
- Hand checks after building (no app was started in this work), together with Hangar:
  - Hangar installed and running (release build, or a debug build with `HANGAR_DEBUG_CHANNEL=1`
    and `HANGAR_NOTE_HANGAR_DIR` naming its data folder for a debug Hangar Note): "Send to Hangar"
    lists the agent sessions, the active one first, no shell; a click leaves a card in Hangar,
    the note shows "Waiting in Hangar"; "Paste" in Hangar clears it, so does discarding the card.
  - A note of more than 8000 characters: "too long" with the count, nothing in Hangar.
  - Hangar not running: the menu item stays (Hangar is installed), the dialog says so calmly;
    Hangar not installed: no menu item.
  - Quit Hangar while a card waits: within about ten seconds the note no longer waits.
  - A sticky note sends its own note; the notes area hidden, the notes area shown.
  - Check together with Hangar: the known answers of `proof.rs` and Hangar's
    `hangar_channel/tests.rs` agree, and a session that ends while its card waits sends
    `send-settled` `discarded`.

## Evidence
- Contract: [[local-channel]], "HTTP", "Server proof", "Hangar's side (phase 2)" with "As Hangar
  built it"; Hangar's ADR 0035 and `partners::clean_message` (read in Hangar's repository on
  2026-11-30, nothing changed there).
- Code: `crates/hangar-note-core/src/to_hangar/` (`client.rs`, `text.rs`, `link.rs`, `tests.rs`),
  `crates/hangar-note-core/src/channel/proof.rs` (`APP_KEY_LABEL`, known answers unchanged);
  `src-tauri/src/hangar.rs`, `commands.rs`, `lib.rs`, `build.rs`, `capabilities/hub.json`,
  `capabilities/note.json`; the window's side in `src/` (`api.ts`, the dialog, `useNotesArea.tsx`,
  `NoteWindow.tsx`), `i18n/*.json`, `src/securityConfig.test.ts`.
- Tests on 2026-11-30, Windows 11, against a server in the test that plays Hangar's side over
  real loopback sockets (`to_hangar/tests.rs`): sessions and a send, each a proven hello without
  token followed by one request with the token, the body exactly
  `{ version, instance, session, text, source }`; an untitled note without `source`; a squatter
  with Hangar Note's own label sees hellos only, never the token or the text; an unproven answer
  is "not delivered"; `unknown-session` (also for an earlier `instance`), `ended`, `busy`,
  `queue-full`, a shell never sent to, more than 8000 characters and an empty text never sent,
  one send per window and second; `send-settled` clears exactly its card and the cursor goes
  back unchanged; `reset` reads the sessions again and a new `instance` drops the old cards; no
  poll without a waiting card unless the notes area is shown and the sessions were read; a failed
  poll waits its pause; a Hangar that stops answering takes its cards along; quitting cuts a
  20 s poll short, and also the worker's read of the sessions from a Hangar silent after the hello
  (under 0.9 s); no endpoint, port 0, the same token twice or nobody on the port: no request.
  Unit tests for every parser rule, every error code with its status, the count after Hangar's
  cleaning and the window's views.

> [!question] Unverified
> Not run against the real Hangar (no app start and no contact with Hangar in this work). That
> Hangar keeps its cards in memory only and loses them when it quits is taken from Hangar's
> ADR 0035, not observed.
