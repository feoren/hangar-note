---
title: "ADR 0022: Team vaults through Hangar's team routes"
type: decision
status: accepted
superseded_by:
tags: [hangar, shared-notes, vault, team, e2e, channel, security, ui, i18n]
sources: []
created: 2026-11-30
updated: 2026-12-18
---

# ADR 0022: Team vaults through Hangar's team routes

## Context
Phase 3 of [[0002-hangar-notes-takeover]]: after solo vaults ([[0021-solo-vaults]]) Hangar Note
opens and writes the shared project notes of a team vault (`.hangar/notes/vault.json` with
`mode: team`). The team's notes key ring comes from the team's `notes-keys` record and stays in
Hangar's process (condition 6 of ADR 0002, "Team notes"). Hangar therefore only transforms
bytes on its channel: `team/status`, `team/open`, `team/seal` and the event kind `team-changed`,
decided in Hangar's ADR 0036 ("Team routes for Hangar Note", accepted 2026-11-30), which is the
binding contract; [[team-routes-contract]] was its draft and is kept as background only. Until
this decision a team vault showed one line ("open them in Hangar") and was never written.

What shapes the design: the ring and the save rule live in one place, so Hangar Note must never
decide a seal on its own and never fall back to another key; every byte of a `.note` file is
written by Hangar Note under contract "shared-vault 1" exactly as for a solo vault; the old-key
verdict of Hangar's ADR 0006 must stay visible until the person edits a note.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Commands | new `team_*` commands | separate shapes | a second capability, label check and window flow for the same notes |
| | the existing `shared_*` commands for both vault kinds (chosen) | one capability, one check, one flow; the kinds differ only below the store | `SharedStatus` gains two states, rows and notes gain `oldKey` |
| Where team logic lives | a second store beside `SharedNotes` | no change to the solo code | every write rule (lock, version check, copy, trash) twice |
| | `SharedNotes` with a key source per vault, `Keys::Solo(ring)` or `Keys::Team` (chosen) | lock, version check, copy, trash and conflict resolution stay one code path | `decrypt` and `seal` of the store dispatch on the kind |
| Telling the window that the team state changed | polling `team/status` | no event | git and keychain work in Hangar on every poll |
| | `team-changed` in the existing `events` long poll (chosen, ADR 0036) | one poll already runs | the poll also runs while a team area is shown or a save waits |
| Encoding of bytes | a codec of our own | no dependency | a second implementation of what Hangar decodes with |
| | `data-encoding` 2 `BASE64URL_NOPAD` (chosen) | the codec Hangar uses, strict on padding, alphabet, white space and trailing bits; already in the tree | one more direct dependency |

## Decision

### Client (`crates/hangar-note-core/src/to_hangar/team.rs`)
- `TeamClient`, one per app, for Hangar's data folder. Each call reads `endpoint.json` anew (a new
  run of Hangar has new tokens) and is one proven exchange of `channel::exchange`: hello with a
  fresh nonce and no token, then the request with a new nonce and `teamToken` on the same
  connection. The proof is keyed from `token` under `APP_KEY_LABEL`; `token` itself never goes
  to a team route. The known answer of ADR 0036 (`/team/seal`, 409 `renewing`) is pinned in
  `team.rs`.
- Every answer is checked whole: `version` 1; `team/status` with exactly the fields its state
  names (vault as 32 lower case hex, `reason` and `save` from their sets, `verified` with
  `unlocked` only); `team/open` one result per entry in the order sent, with the same id, either
  `plain` with `oldKey` and `seen` or an entry code (an unknown entry code reads as
  `unreadable`); `team/seal` the same id and a file of at most 2 MiB whose first line is a `.note`
  header of format 1; a `by` above 256 characters or with a control character reads as no name
  (it only names copies here), never as a refusal, so a person Hangar lets save can save. An error
  code counts only with the status the contract gives it, `from` only on the codes of steps 23
  and 24, `retryMs` only on `busy` (at most 60 s). Unknown fields are ignored.
- Bodies are built in `Zeroizing` buffers of their final size (`to_json_wiped`); plaintexts and
  files are encoded into wiped strings; answers stay in the wiped buffer of the exchange and
  their base64url fields are borrowed from it (a JSON escape in them fails the parse, so nothing
  is copied). Decoded plaintexts are `Zeroizing`. Nothing of a request or answer is logged.
- Limits before sending: `team/status` 64 KiB, `team/open` and `team/seal` 4 MiB; 1 to 64 entries,
  each id once, at most 2 MiB of files together; a plaintext at most `MAX_PLAINTEXT`.
- At most one `team/open` and one `team/seal` at a time (a mutex each, below Hangar's two team
  slots). A `busy` with `retryMs` holds that route back locally until the time is over, so
  waiting never grows Hangar's count; `team-changed` or a new run of Hangar ends the wait.
- The client remembers the `by` of the last seal (the person's name as Hangar knows it), when a
  seal was last refused with `renewing`, `stale` or `busy` (none went through since), when a team area last asked
  `team/status`, a count of team changes, and its `reseal` pace (at most 30 a minute, half of
  Hangar's 60, so the person's own saves always have room).

### Events
`events` gains the kind `team-changed` (`to_hangar/client.rs`). The poll of `link.rs` also runs
while the sink wants the team state (`LinkSink::team_wanted`: a team area asked `team/status`
within 60 s and the notes area is shown, or a seal was refused within 90 s and none went through
since; the window tries a waiting save every 30 s, so a save left behind stops the poll). The sink hears `team_changed` on
`team-changed`, on a run of Hangar not seen before (another `instance`), on a `reset` of the same
run (a `team-changed` may have gone with the cursor), on the first read of the same run after the
poll was idle (its cursor was dropped, and a `team-changed` of that time with it; told once), on
the first good read of the same run after a failed poll (amendment below), and once when Hangar
is gone (two failed polls). A new run and a Hangar gone come as `LinkSink::team_run_changed`:
besides the change it makes the client forget the person's name of the run before (`TeamClient::new_run`,
security review S-I4), so no copy is named after a person of another run. The app's sink counts
the change in the client (cached verdicts are read again, local waits end) and sends the event
`team-changed` without payload to the notes area, which asks `shared_status` again and retries a
waiting save.

Hangar's `events` with `cursor: null` holds its whole `waitMs` and then names only where its log
stands: a `team-changed` of that time is in neither the answer nor the cursor, and a poll with
that cursor reports nothing either (seen in the end-to-end test against Hangar's real channel,
2026-11-30). So the first poll of a run (the start, after an idle time, a `reset` or a failed
poll) asks with `waitMs: 0` for the cursor only, and does so before the sessions are read and
the sink is told: a change before the cursor is in the state read after it, one after the cursor
comes with the long poll that follows, which always carries the cursor. A `reset` drops the
cursor, tells `sessions_changed` and leaves the read of the sessions to the next round, which
starts the run anew (the same run tells `team_changed` once, a new one `team_run_changed`). The
fake Hangar of `to_hangar/tests.rs` swallows a cursorless poll the same way; the test
`a_team_change_right_after_the_start_reaches_the_sink` covers a change right after the start and
right after an idle time.

Amendment 2026-11-30, a failed poll: every failure drops the cursor, and with it a `team-changed`
Hangar may have logged meanwhile. Until then a failure only counted when Hangar was not there at
all for `GONE_AFTER` (two) polls; a passing failure of the same run (an answer against the
contract, a poll cut off, a busy or refusing Hangar, a read that ran out of time, and also a
Hangar away for one poll only, `NotRunning` or `NotProven` below `GONE_AFTER`) told the team area
nothing, so a change of that moment was lost until the next one. Now every failure marks the
cursor as dropped (`Poll::dropped` in `link.rs`), and the first good read of the same run after
it tells `team_changed` once; a new run tells `team_run_changed` anyway, and a Hangar gone keeps
its own rule (told once after two failed polls, then nothing until it answers again). It costs
one more `team/status` after a failure.
Flapping causes no flood: nothing is told while the polls fail, each failure is followed by at
least `MIN_FAILURE_PAUSE` (5 s), and however many failures came in a row, the good read after
them tells the sink once. Tests: `the_first_poll_after_an_idle_time_tells_the_team_area_once`
(one failure, told once), `a_moment_without_hangar_tells_the_team_area_once` (one connection
closed unanswered, `NotProven`: told once, no new run) and
`a_failing_hangar_tells_the_team_area_once_when_it_answers_again` (four failures in a row, one
pause each, told once).

### Store (`crates/hangar-note-core/src/vault/`)
- `SharedNotes::with_team(client)`; an open vault carries `Keys::Solo(ring)` or
  `Keys::Team { client, folder }`, the folder as the window named it (what Hangar knows), not the
  main worktree. Without a client every team call answers `hangar-not-running`.
- Opening goes in batches of 64 files and 2 MiB (`vault/team.rs`, `open_paths`); a scan and the
  trash list read and open one call's worth at a time (a solo vault one file at a time) and keep
  only the metadata and verdicts, or the titles, so no more than one call's bytes and plaintexts
  are in memory. The scan cache keys a team vault's verdicts by the vault id and the count of team
  changes. A batch Hangar does not answer fails the whole call; a single entry that does not open
  counts as unreadable.
- Every write of the person (save, create, rename, a move into the shared notes) is a `write`
  seal of the plaintext with `by` empty; Hangar sets `by`. An edit sets `updated` to now, never
  to a time in the future another computer's clock wrote, and `created` to at most `updated`
  (security review S-F2: Hangar seals only `created <= updated <= now + 24 h`, and a future
  `updated` would win every Git conflict). The seal happens before
  `hangar-notes.lock` is taken; under the lock the version is checked and the answered file
  written. A file changed meanwhile: the answered file is discarded and a second `write` seal
  under a new id is written as a new file, titled `copy_title(title, label, by)` with the `by` of
  the first answer (or the remembered person; when neither is known the copy is sealed, and
  sealed once more under the title with the name the answer gave).
- Restore: under its own id the trashed bytes go back unchanged while the name is free (the mark
  stays, nothing is sealed); else a `restore` seal under a new id, made outside the lock. Hangar's
  `old-key` refusal reaches the window as `old-key`.
- Conflicts: both stages are opened through Hangar, decided by `resolve_marked` (ported from
  Hangar: a side under an old key is never the copy; two old sides that differ stay for the
  person), the copy sealed by `copy` with its deterministic id. A copy an earlier run wrote is
  checked outside the lock and must still hold those bytes inside it; it counts only when its
  title and text are those of the intended copy (security review S-F3: the id is derived from the
  conflict, so a member could put a file of their own there first and make the other side's text
  vanish), otherwise the conflict is left to Git. A refused copy seal leaves the conflict for a
  later status.
- Old keys: rows and notes carry `oldKey`. Only notes Hangar marks `oldKey` and `seen` are moved to
  the newest key without an edit (`reseal`), at most 8 per status, only while `save` is `ok`, one
  hold per note and only while the file still holds the bytes sealed from. Opening, listing and
  every other action never seal a note.
- `renewing`, `stale`, `busy`: nothing is written, never a fallback. The window keeps the text.

### Status and window contract
`shared_status` of a team vault asks `team/status` first. States for the window:

```ts
type TeamReason = "hangarNotRunning" | "hangarOutdated" | "unknownFolder" | "notMember"
  | "notLinked" | "waiting" | "oldServer" | "hangarBusy" | "changed";
| { state: "team"; reason: TeamReason }
| { state: "teamUnlocked"; save: "ok" | "renewing" | "stale"; uncommitted: number;
    ignored: boolean; unreadable: number; resolved: { title: string; copy: string | null }[] }
```
`changed`: Hangar names another vault (or none) than the `vault.json` this app read, or states
`unavailable`, `off`, `solo`, `newerFormat`, `damaged`. `SharedNoteRow` and `SharedNote` gain
`oldKey: boolean` (always `false` in a solo vault). New error codes: `hangar-not-running`,
`hangar-busy`, `not-delivered`, `hangar-outdated`, `renewing`, `stale`, `unknown-folder`,
`vault-changed`, `team-locked`, `old-key`, `hangar-refused`. New event `team-changed` (no payload)
to `hub`. The commands keep their capability and label check (only `hub`, only scope keys).

The window (`src/sharedNotes.ts`, `src/useSharedNotes.tsx`): one calm line per reason ("Start
Hangar to open the team notes" without Hangar, "Try again" only for `hangarBusy` and `changed`);
a team area asks again on focus and on `team-changed`. Open team vaults look like solo ones, with
Hangar's renewing line or the stale line as a hint, the old-key label in the row, Hangar's old-key
line on the page until the person edits the note, and Hangar's question before "Move to this
computer". A save refused with `renewing`, `stale`, `hangar-not-running` keeps its text and is
retried every 30 s and at once on `team-changed`; `hangar-busy` and `not-delivered` after 1, 2, 4,
8 and 16 s, then every 30 s. Texts in all 12 languages, Hangar's own where it has them.

### Search and colors (amendment 2026-11-30)
The search finds a team's notes by their titles only, from the scan cache of the last status, and
never calls `team/open` for a search; colors stay personal in `meta.json`. The rules and the
reason are in [[0021-solo-vaults]], "Search and colors".

### Sticky notes and sending (amendment 2026-11-30)
A team note goes onto the desktop and to an agent session in Hangar as a solo one does; the rules
are in [[0021-solo-vaults]], "Sticky notes and sending". What is a team's own: before "Send to
Hangar" of a note Hangar marks `oldKey` (page and sticky note alike), the window asks Hangar's
question first (`sharedNotes.oldKeySend`, answers "Cancel", which has the focus, and
`sharedNotes.sendAnyway`, Hangar's `paste.sendAnyway`), as condition 1 of [[0002-hangar-notes-takeover]]
wants; the backend reads the note again for the send and answers `{ result: "old-key" }` without
sending while `confirmed` is false (`vault::desk::may_send`), so a mark that came up meanwhile
still asks. Reading for a send never seals the note. A shown shared sticky note keeps the `events`
poll running for the team state as a shown notes area does (`LinkSink::team_wanted` in
`src-tauri/src/hangar.rs`), and `team-changed`, a new run of Hangar and a Hangar gone reach every
shared sticky note as `shared-sticky-changed`: it asks its status again, shows Hangar's calm
line while Hangar is away or the folder is not linked, and tries a waiting save at once.

### Team level (amendment 2026-11-30)
The "Team" level was a placeholder ("Team notes appear here once Hangar is connected") while team
notes already opened in each project's "Shared" group. It is now the overview of the team notes
of every project folder in the sidebar.

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Source of the overview | the existing `shared_status` and `shared_list` per folder, from the window | no new backend surface; the level and the "Shared" group read the same answers | a status writes (below): asking it for every project of the sidebar writes into repositories the person did not open |
| | a read-only `shared_team_overview` per folder (chosen) | reads only; a folder without team notes costs git calls only; the answers carry the group's reasons, rows and error codes, so the level never disagrees with the group | one more IPC command with its capability entry, and a second answer shape |
| | one command that answers every folder at once | one call | the backend would have to know the sidebar's projects and order; one slow folder holds back the others |
| Keeping `team-changed` coming while the level shows | ask the overview again every 50 s | no new command | a `team/status` (git and keychain work in Hangar) per team folder and minute, which the `events` design exists to avoid |
| | the level tells the backend that it shows a team's folder (`shared_team_level`, chosen) | the long poll runs as long as the level shows, at no cost to Hangar beyond the poll | one more small command and a flag in the client |

Why not `shared_status`: it is the status of a project the person looks at, and as such does more
than answer (`src-tauri/src/shared.rs`, `shared_desk.rs`, `vault/conflict.rs`, `vault/team.rs`):
`shared_desk::after_status` brings back the shared sticky notes an open vault left on the desktop
(sticky note windows of several projects at once); `SharedNotes::status` resolves and stages Git
conflicts of note files, a solo vault reseals the notes of a vault that lost a `vault.json`
conflict (`reseal_foreign`) and a team vault reseals up to 8 known old-key notes; every project
with a `vault.json` enters the watch list (at most 32, so the project shown could fall out) and,
open, the search; and a solo vault asks the keychain only to answer whether it is a team's.

Decision (`vault/overview.rs` `SharedNotes::team_overview`, the commands `shared_team_overview`
and `shared_team_level`; `src/teamOverview.ts` pure, `src/useTeamLevel.ts`, `src/TeamLevel.tsx`):
- `shared_team_overview(folderKey, untitled)` answers `notTeam`, `team` with the status's
  `TeamReason`, `teamUnlocked` with `save`, `unreadable` and `notes` (the rows of `shared_list`:
  title, times, color, `oldKey`, `onDesktop`), or `teamFailed` with the error code of a list that
  fails. Hub only, the same scope key check as every `shared_*` command; capability
  `shared-notes` only. It takes no `AppHandle`: it opens no window and emits no event (a test in
  `shared.rs` keeps it so). No `label` is taken, since it names no copy.
- It reads `vault.json` first, by the checks of every read: the folder absolute and not a share or
  device path by its text (`git::is_remote`), the project located through git (the main worktree
  only when its git common dir is the folder's own), `.hangar` and `.hangar/notes` real folders
  inside it, `vault.json` a regular file of at most 2 MiB. No repository, no `vault.json`, a solo
  vault, a damaged one or one of a newer format answer `notTeam` with nothing more asked: no
  keychain, no Hangar. Such a folder costs the git calls of locating it (`rev-parse` and
  `worktree list`), once per run, as the located project is kept.
- A team vault asks `team/status` as the status does (`SharedNotes::team_gate`, shared with it),
  then scans its notes through `team/open` as `shared_list` does. Nothing else: no `git status`
  (which may refresh and rewrite the index), no `check-ignore`, no conflict resolved or staged, no
  note resealed, no lock taken, nothing written to the trash, the history or `absorbed.json`; the
  folder enters neither the watch list nor the search, and the window's title for untitled notes
  is used for this answer only: it is not the store's (`State::untitled`), and the scan cache
  keeps no title for a note whose own one is refused, only the mark, so each reader puts in its own
  text and a copy named after such a note takes the store's (security review H1). A conflicted
  note shows the side Git left in the working tree until the project's own status resolves it.
- What it shares with a status, on purpose: the located project (`State::projects`, git's answer
  for the folder, the same for every caller; every write asks git for the common dir again under
  the lock) and the scan's verdicts (`State::meta`, keyed by the file's stamp, the vault and the
  count of team changes). A later `shared_status` of the same folder takes from that cache exactly
  what Hangar answered for the same bytes in the same team state, so it finds the same notes,
  marks and `seen` verdicts it would have asked for, and still resolves and reseals what the
  overview left. A cache of its own would ask Hangar twice for every note.
- Effects in Hangar, named: `team/status` counts as interest in the team state
  (`TeamClient::status`) and does Hangar's git and keychain work for the folder; `team/open` may
  add files under the newest key to Hangar's seen ledger (`scans_are_known`, Hangar's ADR 0036),
  as Hangar's own list and every scan of the group do; that only lets a later status move such a
  note off a key once the key is old, and opening never seals. A `busy` answer holds the route
  back locally for the group too, as Hangar asked.

  > [!note] Seen ledger while saving is refused (read in Hangar's source, commit `5170947`,
  > 2026-12-01; security review H3)
  > `team/open` learns only while `Open::scans_are_known()` holds, which is
  > `!team || (verified && !stale)` (`src-tauri/src/project_notes.rs:758` to `:762`), and only
  > files that opened under the newest key (`channel_open`,
  > `src-tauri/src/project_notes/channel.rs:396` to `:407`). `team/status` names the save rule
  > from the same two flags (`channel.rs:330` to `:334`): `ok` is `!stale`, `renewing` is
  > `stale && verified`, `stale` is `stale && !verified`. So while `save` is `renewing` or `stale`,
  > the overview's `team/open` writes nothing into the ledger; with `ok` it learns only in a run
  > whose team log is verified. Hangar's ADR 0036 states the same rule ("Recording", the rule of
  > `ProjectNotes::scan_known`).
- While the level shows at least one team folder, the window says so (`shared_team_level(true)`;
  `false` when that ends, once at the start and when the notes area goes); `TeamClient::wanted`
  then keeps the `events` poll running while the notes area is shown, also past the 60 s of
  interest after the last `team/status`, so `team-changed` keeps reaching the level. A hidden
  notes area keeps nothing running, and without a team folder the level keeps no poll. The link
  hands the notes area and the shared sticky notes over apart (`wanted(area_shown,
  sticky_shown)`): the level's flag counts only with the notes area shown, a shown sticky note
  only with a fresh question of its own, a waiting save always (security review N1: a notes area
  hidden in the tray keeps its level mounted and never says it went, so a sticky note alone must
  not keep the level's poll).
- The window asks every project of the sidebar whose scope key the backend knows
  (`sharedFolderKey`, as the group uses it), at most 3 at once (`TEAM_PARALLEL`), and keeps the
  answers in the notes area's model, one update per round, so the level never asks on a render and
  its folders do not move while answers come in. Asked again when the level shows, when the
  projects change, on `team-changed`, on `shared-changed` (that project only; only projects the
  "Project" level watches send it, since the overview watches nothing) and on the window's focus;
  nothing while another level shows.
- A folder shows only when its notes are a team's (`team`, `teamUnlocked`, `teamFailed`), in the
  sidebar's order: its name, then its notes as the rows of the "Shared" group (`SharedRowBody` is
  shared) with the group's count of files that do not open here (`sharedNotes.unreadable`, so a
  folder of only such files never reads as empty), or the group's own line for the reason or the
  error (`teamLine`, `sharedLine`, the same text keys, without a button).
- A click on a note goes the way of a search hit (`openSharedNote`): its project shows in the
  "Project" level and the page opens through the group's waiting request (`pendingOpenStep`); the
  group's own `shared_status` then does what a visit of the project always did.
- `TeamState` is `loading` (blank, `aria-busy`, until every folder answered or a team folder did:
  the empty state never flickers), `empty` (one sentence: link a project to a team in Hangar) or
  `folders`. "New note" stays off on the level; a team note is written in its project.

Tests: `vault/overview_tests.rs` (a team vault with a Git conflict and a known old-key note: after
the overview no byte of the repository, its `.git` with the index, the app's data or Hangar's
folder changed, nothing sealed, the conflict still unmerged, the folder neither watched nor
searchable, no keychain call; a status afterwards resolves and reseals; a solo, plain, damaged,
newer, oversized and missing folder answer `notTeam` with no keychain call, no call to Hangar and
only `rev-parse` and `worktree list`, none at all the second time; a share path refused before
git; a task worktree reads the main worktree's vault; a linked `.hangar` refused; the answer
shapes and lines; a refused title shows the overview's text, leaves no title in the cache and a
copy named after it takes the store's), `to_hangar/team.rs`
(`the_team_level_keeps_the_poll_while_it_shows`, with the notes area hidden and a sticky note
shown),
`shared.rs` (the command reaches no window), `src/sharedNotes.test.ts` (`parseTeamOverview`),
`src/teamOverview.test.ts`, `src/NotesArea.test.tsx` ("on the Team level": no `shared_status`, no
`shared_list`, the level flag) and `src/securityConfig.test.ts` (both permissions only in
`shared-notes`).

> [!question] Unverified
> - How long a round takes with many projects in large repositories (3 at once, `team/status`
>   within 15 s each); not measured.

### Back to solo (amendment 2026-12-18)
A removed member can rewrite `vault.json` of a team vault to solo with the same id. Hangar locks
such a vault (its ADR 0006, amendment 2026-12-09, "a team vault does not go back to solo"), but its
record lies in its own data folder, outside the shared notes folder and both contracts, and covered
only Hangar. Hangar Note now keeps a record of its own in the same format and honors Hangar's (the
solo side in [[0021-solo-vaults]], "Back to solo").
The record, when it is written, what it locks, the residual risks and the tests are described
once, in [[0021-solo-vaults]], "Back to solo (amendment 2026-12-18)".

## Consequences
- Team notes open and save in Hangar Note while Hangar runs; without it the team area says so and
  nothing is written. Ring, save rule and seen ledger stay in Hangar.
- `SharedStatus` has two more states and the window more codes; a window of an older build would
  not parse them, but window and backend ship together.
- The `events` poll runs more often (a shown team area); its rules of [[0020-send-to-hangar]]
  (one poll, at least 250 ms a round, 5 s after a failure) are unchanged.
- "Send to session" of shared notes asks Hangar's old-key question first (resolved 2026-11-30,
  "Sticky notes and sending" above).
- Leaving the page of a shared note, solo or team, never loses text without the person's word,
  as for private notes (resolved): every way out saves first (`leaveShared` in
  `src/useNotesArea.tsx`); a save that fails keeps the page with the warning and "Copy as
  Markdown" while its tries go on, and only a second try by the person within 10 s leaves without
  the text (`leaveStep` in `src/leaveAnyway.ts`). Requests from the command line or Hangar never
  drop text. A page that goes anyway keeps its session trying until a save works
  (`src/useSharedNotes.tsx`). A save that waits for Hangar to start says so in its own sentence
  (`sharedNotes.errorStartHangarSave`).

## Evidence
- Hangar's ADR 0036 (accepted 2026-11-30), read in full: fields, order of checks and codes,
  limits and rates, wiping, the known answer, the four seal kinds, the save rule, `team-changed`,
  "shared-vault 1" with the copy rule of points 6 and 7.
- Hangar's `src-tauri/src/project_notes.rs` `resolve_marked` and `copy_title`, ported unchanged in
  behaviour; Hangar's `src/i18n.ts` (`sharedNotes.renewing`, `oldKey`, `oldKeyLabel`,
  `oldKeyMove`, `moveAnyway`, `restoreOldKey`, `teamLocked`, `oldServer`) for the window's texts.
- Tests over real loopback sockets against a server in the test that plays Hangar's side with a
  real key ring of the vendored crypto crate (`to_hangar/team_fake.rs`): `to_hangar/team_tests.rs`
  (proof and token separation, squatter and unproven answers, no Hangar, a new run, every
  refusal, `retryMs` held back locally, one open and one seal at a time, limits never sent),
  `vault/team_tests.rs` (open, save, create, rename, trash, restore under a new id and `old-key`,
  old keys marked and resealed only when known, every refusal leaving the file as it was, a
  changed file becoming a copy named after the person, no Hangar and a restart, a merge conflict
  through `copy`, 130 notes in exactly 3 `team/open`, a note with times 48 h in the future that still saves, a planted conflict copy that leaves the conflict to Git), `to_hangar/tests.rs` (`team-changed`, a new instance and a vanished Hangar
  reach the sink, the first read after an idle time tells it once, a new run makes the client forget the person), unit tests of every parser and the known answer.

> [!question] Unverified
> - Not yet run against Hangar's real routes: Hangar builds its side in parallel. The shapes come
>   from ADR 0036 and the fake follows them; known answers for a 200 and a refusal of each route
>   beyond the pinned seal refusal are to be pinned once Hangar sends them.
> - That `team/status` answers within the client's 15 s in a large repository.
> - Hangar's `by` limit: Hangar's ADR does not bound `by` (`TeamService::person` is the account's
>   name); the client names no copy after a `by` above 256 characters and keeps the seal.
