---
title: "ADR 0021: Shared project notes in solo mode (recovery code)"
type: decision
status: accepted
superseded_by:
tags: [hangar, shared-notes, vault, e2e, keychain, git, security, ui, i18n]
sources: []
created: 2026-11-30
updated: 2026-12-24
---

# ADR 0021: Shared project notes in solo mode (recovery code)

## Context
Phase 3 of [[0002-hangar-notes-takeover]]: Hangar Note opens and writes the encrypted shared
project notes of a repository, `<main worktree>/.hangar/notes/`, which Hangar built under its
ADR 0006. Solo mode needs no running Hangar: the notes key ring lies in the OS keychain
(`hangar-notes` / `notes/<vault>`) and a recovery code opens it on another computer. Team mode
stays out of this decision: it waits for `team/open`, `team/seal` and `team/status` in Hangar's
channel ([[team-routes-contract]]). The format as Hangar built it, with its known answers, is
[[hangar-solo-vault-format]].

What shapes the design: the files are shared through Git with other computers, so a single byte
of difference from Hangar's format makes a note unreadable for the person elsewhere; the key
material is the most sensitive data the app ever holds; Hangar writes the same folder and keeps
no lock across processes.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| Crypto code | write the notes part again (about 600 lines) | fewer dependencies | a second implementation of a security format that must stay bit identical |
| | vendor `hangar-team-crypto` and `hangar-team-protocol` unmodified under `vendor/`, origin and commit recorded (chosen; the Hangar relay does the same) | exactly Hangar's code and tests, known answers included | pulls `hpke`, `ed25519-dalek` and `unicode-normalization` (Unicode-3.0) into the build although solo uses none of them |
| | a Git dependency on the Hangar repository | no copy | the build needs network and a public repository's history; the relay's precedent is the vendored copy |
| Keychain | an own service name | no shared entry | a vault Hangar turned on would need the code again on the same computer |
| | Hangar's entry, same crates and modifiers (`keyring` 4.2, `keyring-core` 1, persistence `Local` on Windows) (chosen) | a vault opens in both apps without the code | two apps write one entry; mitigated by the union rule (keys only added) and "unusable is never overwritten" |
| Writing next to Hangar | trust atomic renames only (Hangar today) | nothing new | two apps saving one note lose a version silently |
| | an OS file lock `hangar-notes.lock` in the repository's Git common dir, held for each write and each conflict resolution, plus a check that the file still has the bytes it was read with (chosen) | never inside the worktree, never tracked, one per repository for every worktree; the byte check covers a Hangar that does not take the lock yet | Hangar must adopt the lock to close the last window; proposed to Hangar as contract "shared-vault 1" |
| Trash | Hangar's trash folder | one trash | Hangar's local data is Hangar's; it would couple two private folders |
| | Hangar Note's own data folder, `shared/<vault>/.trash/` (chosen, as Hangar does in its own) | each app owns its data | a note deleted in Hangar is restored in Hangar |

## Decision

### Code and dependencies
- `vendor/hangar-team-crypto` and `vendor/hangar-team-protocol`: unmodified copies of Hangar at
  commit `eedbfa40224dbcd0c1970cc9b34a1b05793e4491`, MIT, with a `vendor/README.md` naming origin
  and commit per crate. An update is a new copy of a newer commit, never an edit in place.
- `hangar-note-core` gets the module `vault` (pure logic plus file and Git I/O, no Tauri):
  locate, read `vault.json`, keychain, prepare and enable, unlock, list, read, create, save,
  rename, delete into the trash, restore, move private and shared, conflict resolution, status.
  Its tests carry Hangar's known answers ([[hangar-solo-vault-format]]).
- Git is called as an argv array with Hangar's hardening (no hooks, no fsmonitor, no optional
  locks, no lazy fetch, no protocols, filters neutralized, 10 s timeout for each call, also within
  one status, where a shared deadline failed on a busy machine); its output is parsed, never
  shown. On Windows every git call starts suspended inside a Job Object with
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and runs only once it is in the job, so a timeout ends git
  and every process it started (`TerminateJobObject`); Git for Windows' `cmd\git.exe` starts a
  second `git.exe` a plain kill leaves running. Resuming checks that the opened thread belongs to
  the started process (`GetProcessIdOfThread`), else git is not run. On Unix git leads its own
  process group, which is signalled only while git is not reaped yet (its pid, and so the group
  id, cannot belong to another process then).
- Writing git calls run without any filter: a resolved file is staged with
  `git hash-object -w --no-filters` and `git update-index --add --cacheinfo 100644,<oid>,<path>`,
  never `git add`; the filter overrides remain only for `git status`.

### Where shared notes show
For every working folder Hangar Note knows (the scopes of the private notes root), the notes area
shows a "Shared" group under that project once `vault.json` exists, or the action "Share notes
through Git" when the folder is a Git repository without a vault. Team vaults show one calm line
("These notes belong to a team; open them in Hangar") and are never written. Amended by
[[0022-team-vaults]]: team vaults now open and save through Hangar's team routes with the same
commands; `{ state: "team" }` carries a `reason`, and `teamUnlocked` is a new state.

### Turning on and unlocking
As Hangar: two steps, the code shown once in 8 groups of 4, copy (clipboard cleared after 60 s if
it still holds the code) and "Save as file" (refused inside any Git repository), "Turn on" only
after "I have saved the code", the keychain written before the files, nothing staged or committed.
A locked vault shows "Unlock with the recovery code"; a wrong code, a typo and a team code are
three plain answers, never errors.

### Writing next to Hangar (contract "shared-vault 1", agreed with Hangar, its ADR 0036)
- Every write in `.hangar/notes` (save, create, rename, delete, restore, move, conflict
  resolution, turning on) runs under an exclusive OS lock on `<git common dir>/hangar-notes.lock`,
  taken with `fsio::take_lock` semantics: at most 2 s, tried every 10 ms (Hangar's `LOCK_TIMEOUT`
  and `LOCK_PAUSE`); after that the answer is `busy` and nothing is written.
- One hold covers exactly one note: read, version check, write. Sealing (encryption) always
  happens before the lock is taken; re-encrypting several notes takes one hold per note, never a
  whole batch under one hold.
- The version of a note is the SHA-256 of the whole sealed file as 64 lower case hex digits. A
  save re-reads the file under the lock and writes only if it still has the version the editor
  opened; otherwise the editor's text becomes a new note titled `copy_title(title, label, by)`
  (`"<title> (<label>)"`, or `"<title> (<label>, <by>)"` when the note names a last editor; the
  label comes from the window), written as a new file that never replaces an existing one; the
  other app's version stays.
- Rename and delete carry the same version check: bytes that changed since the editor read them
  are neither renamed nor deleted; the answer is `changed`.
- Conflict resolution: each conflict is decided and its copy sealed outside the lock; under the
  lock `git ls-files -u -- <path>` is asked again and the stages are read again. A path that is no
  longer unmerged, or whose stages changed, is left alone (no copy). The working tree file must
  still hold stage 2 as Git left it (or be missing when ours deleted it), or the kept bytes an
  earlier run cut short wrote; a text saved into it while the conflict waited is never
  overwritten, and the path stays for later. Writing the kept file, the copy and staging both
  paths happen under the same hold; the copy is staged before the conflict path, so a run cut
  short leaves the conflict open, never a resolved path without its copy. A hold that finds the
  notes folder missing writes nothing (`check_notes_dir` answers `false`), and no write ever makes
  the folder again.
- The id of a conflict copy is the same for every run over the same conflict: the first 16 bytes
  of SHA-256 over a fixed label, the vault id, the note id and both stages (each with a presence
  byte and its length), with the version and variant bits of a UUID v4. A copy that already
  exists and opens with the ring is only staged again; a run cut short (a locked index, a crash)
  never makes a second copy. New files (notes, copies) are renamed into place only while the name
  is free (`fsio::write_atomic_new`, `rename_no_replace`), never over an existing file.
- After two branches turned notes on, the losing vault's id is recorded under the lock, before
  anything is staged, in Hangar Note's data folder (`shared/<kept vault>/absorbed.json`, changed
  by read, modify, write under its own lock). Then the loser's notes are sealed anew into the kept
  vault, one hold per note; a note that fails is counted and logged, the others go on. Every
  status seals anew the files whose header names a key of a recorded loser only, with the loser's
  ring from this run or the keychain, so a restart finishes the work; a file of any other vault
  this computer happens to know is never sealed into this one. The record is kept for good and
  never pruned by itself: it holds vault ids only, and a note of an absorbed vault may still turn
  up later (from another branch) and is then sealed anew as well. Since 2026-12-24 all of this
  happens only when both vaults are confirmed for this repository ("The vault of a repository").
- Lock order: the private scope lock first, then `hangar-notes.lock`. Hangar Note never holds both
  at once (a move takes and releases each in its own step).
- Fail closed: the lock path is asked of git again for every write. If git is missing, the
  common dir fails Hangar's `gitdir_allowed` rule or is not the one the project was located with,
  or `HEAD` or `objects` are missing there, the lock cannot be taken and nothing is written
  (`lock-unavailable`). Without a valid git common dir nothing is written at all. A git that is
  found but cannot be started or does not answer in time writes nothing either, and answers `git`
  (amended 2026-11-30): that is passing ("Try again"), not a sign of a broken repository.

### Security
- The ring and the code live in `Zeroizing` buffers, never in `Debug`, logs, errors, the window or
  `meta.json`. The window never receives key material; the code reaches it only to be shown once
  during setup.
- The window gets new commands only through a capability of its own, checked per window; paths
  come only from scopes the backend knows, never from the window.
- Only regular files, no links or junctions (Hangar's folder checks), read caps as Hangar. The
  notes folder is made one level at a time (`fs::create_dir`, never `create_dir_all`), checked
  before and looked at without following a link after each step.
- The event `shared-changed` names a project by its scope key only, never a path or a title
  (see "Commands").
- A debug build keeps the key rings in memory only and never touches the keychain, unless
  `HANGAR_NOTE_REAL_KEYCHAIN=1` is set; a release build uses Hangar's keychain entry.
- A copied recovery code is cleared from the clipboard after 60 s, and when the app ends, if the
  clipboard still holds it; the copy kept for that comparison is wiped once used.

### Additional data
Colors, sticky places and other Hangar Note data of shared notes stay personal in `meta.json`
keyed by vault and note id; nothing is added to `vault.json` or the inner meta line
([[0002-hangar-notes-takeover]], "Index files stay readable").

### Search and colors (amendment 2026-11-30)
- **Colors** (`vault/looks.rs`): each shared note can take one of the eight colors. The entry lives
  in `meta.json` under the scope `shared-<vault id>` and the note id, so it can never collide with
  a private scope (`general` or 32 hex digits) and follows the note into every worktree and clone
  of the project on this computer. Every change is `MetaStore::update` or `MetaStore::rename`: a
  read, modify, write under `.meta.json.lock` (`fsio::take_lock`), never a copy from memory. As
  for private notes the entry stays while the note is in the trash; a note restored under a new
  id, a save kept as a copy (`savedAsCopy`) and a move between the private and the shared notes
  carry the color over (a private note without an entry of its own leaves the shared one at the
  default). Rows (`SharedNoteRow`, `SharedTrashRow`) carry `color`; only a note that exists gets
  an entry. The notes area's color filter acts on the "Shared" group too, and its counts include
  the shared notes; a chosen category hides them, since categories are kept for private notes
  only.
- **Search** (`vault/search.rs`): the notes area's search and the quick search find shared notes,
  title hits first, then the newest, as private ones; at most 50 per search, and the quick search
  merges them with the private hits into its 8 rows (`quick_search::quick_search`). Only projects
  whose last status in this run answered `unlocked` or `teamUnlocked` are searched (at most 32,
  the one opened longest ago goes first); any other status ends that. A search never unlocks: a
  solo vault counts only with the ring this run holds already (never read from the keychain for a
  search), and it runs no git (the project located by the status) and never starts Hangar. Its
  plaintexts are opened one note at a time into `Zeroizing` buffers, with the lower case copy
  wiped too, within 2000 files and 32 MiB of sealed bytes per search; no index is kept and nothing
  is written. A hit names the project by the last part of its folder, never a path. Its excerpt
  is cut with the wiped lower case copy (`notes::excerpt_in`), and every excerpt, private ones
  too, leaves out control and invisible characters (direction marks, ESC) but keeps the joiners
  an emoji or a script needs.
- **Why a team vault is searched by title only:** its texts would need every note file sent to
  Hangar for each search, in `team/open` batches of 64 files and 2 MiB, one call at a time, beside
  the person's saves and within the rates of Hangar's ADR 0036. The scan cache already holds each
  note's title and times from the last status, keyed by the vault and the count of Hangar's team
  changes; the search reads only that, so it costs Hangar nothing, and a changed team state (a new
  key, a new run of Hangar, Hangar gone) finds nothing until a status read the notes again.
- **Commands** (only `hub`, only scope keys): `shared_set_color` (`folderKey, id, color`, answers
  the color) and `shared_search` (`query`, answers
  `{ folderKey, id, title, project, excerpt, updatedAt, color }[]`; a team hit has an empty
  excerpt). The quick search's `QuickHit` gains `shared`; `open_search_hit` takes `shared` and
  checks a shared hit again (`SharedNotes::search_target`: a project still searchable under that
  key, a canonical id, a note file there), then asks the notes area as `open --shared` does
  (`openShared`, the folder becomes "This project").

### Sticky notes and sending (amendment 2026-11-30)
Any shared note, solo or team, can sit on the desktop as a sticky note ([[0001-foundation]],
[[0018-see-through-and-arranged-sticky-notes]]) and go to an agent session in Hangar
([[0020-send-to-hangar]]), as a private note can. Core in `crates/hangar-note-core/src/vault/desk.rs`.
- **Windows.** Label `shared-note-<n>`, a number of this run (`desk::is_label`), never a path, a
  scope key or a note id. The backend's `Desk` (one per app) keeps per label the working folder
  (only there), its scope key, the vault's `meta.json` scope and the note id; one window per note.
  Every command of such a window takes its note from the `Desk`, and a save or rename names the
  id the window believes it shows, which must match (`Desk::checked`, else `not-allowed`).
  Reading, saving, renaming and sending also check that the working folder still holds the vault
  the note came from (`desk::same_vault`, else `not-allowed`). Only the call that placed a note on
  the desk builds its window, so a second click or reopen never races it. A save
  kept as a copy moves the window onto the copy (`desk::save`): the entry was carried over by
  `looks::save`, the copy gets `open`, the old note loses it, the window is retitled, and the
  window says "saved as a copy" in one quiet line while the person goes on typing in their own
  text.
- **Personal data.** Place, size, color, "Keep on top", "See-through" and `open` are the note's
  entry in `meta.json` under `shared-<vault id>`, each change a read, modify, write under
  `.meta.json.lock` (`MetaStore::update`); the `BoundsSaver` gets the entry with each move
  (`BoundsMessage::Moved(label, key, bounds)`), since a shared label does not name it.
- **Start.** `windows::restore` skips the `shared-` scopes: a start never reads the keychain or asks
  Hangar for them. A shared note left on the desktop keeps `open` and comes back once its vault
  opened in this run: after every `shared_status` of the notes area that answers `unlocked` or
  `teamUnlocked`, `shared_desk::reopen` builds the windows of that vault's open entries that have
  none (a note gone meanwhile loses `open`). "Open" therefore means open in this run, as for the
  search above.
- **State changes.** A status of the notes area that does not open a folder, a change from outside
  (the watch's poll), `team-changed`, a new run of Hangar and a Hangar gone send
  `shared-sticky-changed` (no payload, `emit_to` the label, a name of its own so the notes area's
  untargeted listeners never hear it) to the sticky notes concerned; each asks
  `shared_sticky_status` again and also on the focus while it shows a line or a team's note. A
  vault that does not open shows one calm line instead of the text (`sharedNotes.ts`
  `stickyBody`: locked, damaged, newer, a team's reason such as "Start Hangar", a note deleted
  elsewhere), without "Turn on" or "Enter code", which belong to the notes area: such a line
  offers "All notes" instead (`open_hub`), so it never ends in a dead end. Text that waits
  for its save stays under the line and is retried as on the page (`failedSave`); without such
  text the plaintext leaves the editor and the session ends until the vault opens again
  (`stickyLetsGo`). A close that fails after a save keeps the session, so later typing is still
  saved; closing while
  a save fails warns and offers "Copy as Markdown", and only a second close within 10 s goes
  without it (`leaveAnyway.ts`).
- **The notes area.** Rows carry `onDesktop` (the entry's `open`); a click on such a row, a search
  hit or a request brings the sticky note forward (`shared_to_desktop`) instead of opening the
  page. The page's menu gains "On the desktop" (saves, leaves the page, puts the note there) and
  "Send to Hangar" while Hangar is installed. Moving a note on the desktop to this computer is
  refused with `on-desktop`, as for a private note. A sticky note's ordinary save is Hangar
  Note's own write, which the watch leaves out, so the group asks for its state and list again
  when the notes area gets the focus back while one of its notes sits on the desktop
  (`sharedNotes.ts` `asksOnFocus`); a copy, a rename and closing tell it at once.
- **Sending.** The text is saved first (page: its session's flush; a note on the desktop: its
  sticky note's save through `windows::flush_window`); a failed save sends nothing. The backend
  reads the saved note into `Zeroizing` memory (`desk::send_source`) and sends it through the
  existing `HangarLink::send` (agent sessions only, Hangar's count, 8000 characters, never cut),
  as `NoteKey { scope: <scope key>, id }`, so "Waiting in Hangar" shows by scope key and id. A
  team note under an old key asks first ([[0022-team-vaults]], "Sticky notes and sending").
- **Commands.** Notes area (`shared-notes` capability): `shared_to_desktop` (`folderKey, id`) and
  `send_shared_to_hangar` (`folderKey, id, session, confirmed`, answers `SendView` or
  `{ result: "old-key" }`). A shared sticky note (capability `shared-note`, windows
  `shared-note-*`, nothing of a private sticky note's): `shared_sticky_status` (`label, untitled`),
  `shared_sticky_read` (answers `{ folderKey, note, color, onTop, seeThrough }`),
  `shared_sticky_save` (`id, text, version, label`), `shared_sticky_rename` (`id, title, version`),
  `shared_sticky_set_look` (`change`: `{ kind: "color", color }`, `{ kind: "onTop", on }` or
  `{ kind: "seeThrough", on }`), `shared_sticky_close`, `send_shared_sticky_to_hangar`
  (`session, confirmed`), plus `note_flushed`, `copy_text`, `open_hub`, `get_settings`,
  `window_ready`, `hangar_installed`, `hangar_sessions` and `hangar_waiting` (its own note only),
  whose label checks accept a shared sticky label (`windows::is_sticky`). `src/securityConfig.test.ts`
  holds both capabilities to this.
- **Window.** `src/SharedNoteWindow.tsx` (picked by label in `src/main.tsx`), with the private
  sticky note's header, menu, fade and formatting keys (`src/shortcuts.ts`), no "New note", no
  "Delete" and no versions.

### Back to solo (amendment 2026-12-18)
`vault.json` is writable by every past member of a team, so a removed member could set a team
vault back to `"mode": "solo"` with the same vault id; the solo ring of the vault's solo days stays
in this computer's keychain after the switch, and Hangar Note would open the vault with it and seal
new notes with a key that member may hold. Hangar Note follows Hangar's answer (its ADR 0006,
amendment 2026-12-09, "a team vault does not go back to solo"); the team side is in
[[0022-team-vaults]], "Back to solo".
- **The record.** Once Hangar opens a vault here as a team's, Hangar Note writes
  `<Hangar Note data folder>/shared/<vault id>/team` (beside the shared trash), content
  `hangar-team-vault 1` and a newline, at most 64 bytes: file name, content and limit as Hangar's
  own record (`project_notes/team.rs`, its ADR 0006, amendment 2026-12-09), so either app can read
  the other's. Code: `crates/hangar-note-core/src/vault/team.rs` (`team_marked`, `mark_team`,
  `served`).
- **When it is written.** In the status after `team_gate` confirmed that Hangar serves this very
  vault id, before any note is read or written; and on every answered `team/open` or `write`,
  `copy` or `restore` seal of an open vault (`TeamKeys::record`, set by `open_by` and the status),
  so a sticky note after a restart, the earlier versions and the local channel, which open notes
  without a status, record it too. A record that cannot be written is an error: nothing goes on
  unprotected. A team `vault.json` alone, which anyone with write access can commit, records
  nothing, so it can never lock a solo vault by itself.
- **Hangar's record is only read.** `SharedNotes::with_hangar_dir` (fed by
  `src-tauri/src/shared.rs` with `hangar::hangar_dir()`) also honors
  `<Hangar data folder>/notes/shared/<vault id>/team`; Hangar Note never writes there.
- **Solo with a record is locked.** The status answers `Locked { reason: downgraded }`
  (`LockReason::Downgraded`) before the keychain is asked; `open_by` (every list, read, write,
  trash, restore, move, earlier version) and the recovery-code unlock refuse with
  `VaultError::Downgraded`, code `downgraded`, before a code slot is opened; the search leaves the
  vault out; a `vault.json` conflict with such a solo side is left to the person; an absorbed
  vault with a record lends no key to `reseal_foreign`. The window shows
  `sharedNotes.downgraded`, with no action. A record that is no regular file, a folder, too large
  or not readable counts as present.
- **Residual risks.**
  - `team_overview` (the Team level) only reads and records nothing; the status of the same
    folder, asked on every focus, does.
  - A rewrite to solo before this update, on a computer where neither app had recorded the vault,
    is not recognized: the solo ring in the keychain still opens it.
  - Hangar reads Hangar Note's record too: its `team_marked` also checks
    `<Hangar Note data folder>/shared/<vault id>/team`, only reading, by the same rules (missing
    is no, anything but a small regular file is yes). In Hangar's main since commit `b9d90332`
    ("honour Hangar Note's team record before opening a solo vault", `with_peer_marks`), read in
    its code, unreleased (the release after 0.22.0); until a Hangar with it
    runs, a vault only Hangar Note saw as a team's is protected in Hangar Note only.
  - As in Hangar, the record has no way out in the app; a branch from before the switch to a team
    shows "locked" until it moves on, and the record is removed by hand.
- Tests: `vault/team_tests.rs` (`a_team_vault_set_back_to_solo_stays_locked`,
  `a_team_vault_hangar_does_not_open_is_not_recorded`,
  `a_team_vault_opened_without_a_status_is_recorded_too`), `vault/tests.rs`
  (`a_vault_hangar_knew_as_a_teams_is_not_opened_as_solo`,
  `a_vault_json_conflict_of_a_vault_known_as_a_teams_is_left_to_the_person`,
  `a_folder_in_place_of_a_team_record_counts_as_one`,
  `an_absorbed_vault_known_as_a_teams_lends_no_key`), `src/sharedNotes.test.ts`,
  `src-tauri/src/windows.rs` (the code).

### The vault of a repository (amendment 2026-12-24)
`vault.json` is a file anyone who can push may replace, and the keys of every vault the person ever
opened lie in one keychain, found by the vault id alone. A `vault.json` of another project whose
key is on this computer therefore opened without a word: new notes were sealed for the people of
that other project, and in a conflict the foreign vault could win and take all the project's notes
under its key. A security check reproduced it.
- **The record.** Hangar Note keeps per repository (the git common dir, so all worktrees of a clone
  share it) which vault ids the person confirmed:
  `<data>/shared/repositories/<sha256 of the common dir>.json`, vault ids only, at most 64, the
  oldest goes first, changed by read, modify, write under its lock. Code: `vault/bound.rs`.
- **What confirms.** Turning shared notes on, the right recovery code, or an explicit yes
  (`shared_accept` with the id the person was shown; another one meanwhile is not covered).
- **A yes replaces, a code adds.** The yes to a changed vault makes it the only confirmed one: the
  earlier one, put back later, is asked about again, and a conflict between the two is never
  settled by itself. A code entered, or notes turned on here, stays beside the ones before, since
  two computers that both turned the notes on need both vaults for the conflict that follows. The
  window offers the code only for a confirmed vault or in a repository without a record, so there
  it never adds a foreign vault beside the own one.
- **The first vault** seen in a repository is taken over without a question only if it opens every
  `.note` file beside it (its own keys, or those of a vault it absorbed here; a team's through
  Hangar). Otherwise the vault may have been swapped before this record existed, and it is asked
  about like any other. One damaged note, or one of a newer format, costs one yes. Without the key,
  or while Hangar does not answer, nothing is recorded: the group asks for the code or names
  Hangar, and the notes decide once they can be opened. A folder without notes is taken over.
- **The question.** The group's line says that there are shared notes not confirmed here, which is
  also true with an unreadable record. "Use these notes" first says who can read along; only the
  button in that dialog confirms.
- **Another vault** answers `{ state: "changed", vault }` before the keychain, Hangar or a conflict
  is touched; every list, read, write and move refuses with `vault-unconfirmed`, the search and the
  Team level leave its notes out. The group shows one line and "Use these notes".
- **A conflict about `vault.json`** is settled, and notes are sealed anew, only between vaults that
  are both confirmed here. Otherwise it stays open and no byte changes.
- **A record that cannot be read** confirms nothing and never counts as "no vault seen yet"; the
  explicit yes writes it anew.
- **Unchanged:** a colleague's new code (same vault id), solo to team (same id), a moved vault
  folder of another worktree, team vaults through Hangar.
- **Residual risks.**
  - Trust on first use: a new clone and a moved repository folder (another common dir) take what
    they find. Whoever swapped the file before the first look and also removed the project's notes,
    or replaced them all, is not noticed.
  - A code still adds: if someone talks the person into entering a foreign vault's code while the
    own vault stays confirmed (the command `shared_unlock` allows it, the window does not offer
    it), a later `vault.json` conflict in which the foreign id sorts first seals the project's notes
    for that vault without another question.
  - Two vaults of the same person on two branches ask at each switch once one was accepted by a
    yes, and their conflict is then left to Git.
  - A conflict a colleague settled in favor of the other vault asks once on every other clone.
  - Someone with write access to this computer's app data can change the record; they could read
    the keychain as this person as well.
  - Hangar itself binds a solo vault to nothing (state of its code 2026-12-24), so the same swap
    still works while the notes are open there.
- Tests: `vault/bound_tests.rs`, `src/sharedNotes.test.ts`, `src/NotesArea.test.tsx`.

## Consequences
- **An older version of a note can be put back** (residual risk, 2026-12-24). A sealed note proves
  who may write it and that it was not altered, not that it is the newest: whoever can write in the
  repository can commit an older `<id>.note` of the same vault again, and it opens as the note's
  present text. The Git history shows it, and this computer's earlier versions still hold what it
  read before. Closing it needs a counter or a signed index both apps know, a change of the format
  with Hangar; not planned.
- **A move into the shared notes leaves plain text behind** (2026-12-24): the private note goes to
  the private trash, unencrypted, and keeps its earlier versions. Nothing more is deleted; the
  notice after the move and the guide say so.
- The person reads and writes shared project notes without Hangar running.
- **Residual risk (state 2026-12-18):** Hangar adopted "shared-vault 1" with Hangar 0.19.0
  (commit `88a82502` of Hangar, first in tag `v0.19.0`): `project_notes.rs` `hold` takes
  `hangar-notes.lock` in the Git common dir and `commit` writes only if the sealed bytes on disk
  are still the ones read; a save over a changed file becomes a copy. Read in Hangar's code only,
  not run. What remains:
  - **A Hangar before 0.19.0** (0.18.x has the private notes contract only) takes no lock for
    shared notes; the byte check then catches all but a race of a few milliseconds, in which one
    of the two saves is replaced.
  - **Hangar's unchecked `write_note`** (private notes) is not used for shared notes: the Tauri
    command always calls `write_note_checked`, which for a shared note goes to the sealed check
    above. The shared `write_note` (`expected = None`) has no caller outside tests; a move into
    shared notes uses `create_with`. The private-side gap of `write_note` is in
    [[0005-shared-notes-folder]], amendment 2026-12-18.
  - Git itself: two branches or clones that change one note are merged by Git, never by the lock
    (conflict resolution above).
- Hangar keeps routing shared notes to itself until it decides otherwise (its
  `hangar_note.rs:343-347`); both apps work on the same files.
- Earlier versions ([[0019-earlier-versions]]) did not cover shared notes in this step: their
  plain text would sit unencrypted in the data folder. Resolved by
  [[0023-earlier-versions-of-shared-notes]] (2026-11-30): a version of a shared note, solo or team,
  is the sealed `.note` file a save replaced, kept as it was in the private notes' history tree
  under `shared-<vault id>`, and opened only in memory.
- On macOS reading Hangar's keychain item may ask the person once (unverified, see
  [[hangar-solo-vault-format]]).
- Shared sticky notes (amendment 2026-11-30) were checked in the browser harness only (check
  scenes `shared-sticky`, `shared-sticky-locked`, `shared-sticky-old-key` of
  `tools/readme-shots`); no app was started. Hand checks after building, in an isolated debug
  start: a shared note onto the desktop and back, its place, color, "Keep on top" and
  "See-through" after a restart; after a restart it stays closed until the notes area shows its
  project, then comes back on its own; a save while another app changed the note goes on in the
  copy; "Send to Hangar" from the page and the sticky note, and a team note under an old key asks
  first; Hangar quit while a team sticky note is open shows "Start Hangar" and keeps typed text.
  > [!question] Unverified
  > That a window built by `shared_desk::reopen` from the status thread shows and keeps its place
  > as one built at the start does, and that `emit_to` a `shared-note-<n>` label reaches only that
  > window's listener with `{ target }`, were not observed in the app (the latter is the rule of
  > [[0001-foundation]], "Evidence", for any label).
- Open: the shared trash `shared/<vault>/.trash/` keeps deleted notes without a time limit. The
  private trash has no retention period either; once one is decided, it applies to both.

## Evidence
- [[hangar-solo-vault-format]]: Hangar's code at `eedbfa40`, its ADR 0006, its known answers.
- The vendored copy in the Hangar relay (`hangar-server/vendor/`) as precedent.

## Commands

Built 2026-11-30 (`src-tauri/src/shared.rs`, core `crates/hangar-note-core/src/vault/`). Only the
notes area (window label `hub`) may call them: capability `capabilities/shared-notes.json` and a
label check in every command (`not-allowed` otherwise). Arguments are camelCase in `invoke`.

`folderKey` is the scope key of a working folder (32 hex digits, `notes::folder_key`): the key
of "This project" of the notes area or of a private scope whose `folder.json` names its folder.
`general` and unknown keys answer `invalid`. The window never sends a path. The key of "This
project" comes with `get_status` as `projectKey` (`string | null`, next to `project`), so a project
Hangar opened (`open --folder`) has its shared group although it has no private notes yet and so
no entry in `list_note_folders`. Chosen over adding the project to `list_note_folders`: that list
counts private notes per scope, and an empty scope there would change the private notes area.

`label` is the copy label (`sharedNotes.otherVersion`): trimmed, 1 to 40 characters, no control
characters, no `(`, `)` or `,`. `untitled` is the title shown for a note whose title is refused.
`version` is always the value the last read, create, save or rename returned.

| Command | Arguments | Answer |
| --- | --- | --- |
| `shared_status` | `folderKey, label, untitled` | `SharedStatus` |
| `shared_prepare` | `folderKey` | `string`: the recovery code (8 groups of 4, starts with `N`); the same while the setup waits (15 min) |
| `shared_cancel` | `folderKey` | `null`; drops the waiting setup |
| `shared_copy_code` | `folderKey` | `null`; code on the clipboard (excluded from clipboard history), cleared after 60 s if still there |
| `shared_save_code` | `folderKey, heading` | `SaveCode`; opens the save dialog (`hangar-notes-recovery-code.txt`), writes `"{heading}

{code}
"` owner only |
| `shared_enable` | `folderKey, label, untitled` | `SharedStatus` |
| `shared_accept` | `folderKey, vault, label, untitled` | `SharedStatus`; confirms `vault` for the repository if it is still the one there |
| `shared_unlock` | `folderKey, code, label, untitled` | `Unlock` |
| `shared_list` | `folderKey` | `SharedNoteRow[]`, changed last first, then title |
| `shared_read` | `folderKey, id` | `SharedNote` |
| `shared_create` | `folderKey, title` | `SharedNote` (empty text) |
| `shared_save` | `folderKey, id, text, version, label` | `Saved` |
| `shared_rename` | `folderKey, id, title, version` | `string`: the new version |
| `shared_delete` | `folderKey, id, version` | `null`; into `<data>/shared/<vault>/.trash/` |
| `shared_trash` | `folderKey` | `SharedTrashRow[]`, newest first |
| `shared_restore` | `folderKey, id` | `string`: the id (a new one if the old id is taken) |
| `shared_move_in` | `folderKey, id` (private note id) | `MovedIn`; emits `notes-changed` to `hub` |
| `shared_move_out` | `folderKey, id` (shared note id) | `MovedOut`; emits `notes-changed` to `hub` |

JSON forms (times are Unix milliseconds from inside the encryption):

```ts
type SharedStatus =
  | { state: "unavailable" }                  // not a Git repository, or no git
  | { state: "off" }                          // repository without vault.json: "Share notes through Git"
  | { state: "locked"; reason: "needsCode" | "damaged" }
  | { state: "newerFormat" }
  | { state: "changed"; vault: string }       // not the vault confirmed for this repository
  | { state: "team" }                         // "These notes belong to a team; open them in Hangar"
  | { state: "unlocked"; uncommitted: number; ignored: boolean; unreadable: number;
      resolved: { title: string; copy: string | null }[] };
type Unlock =
  | { outcome: "unlocked"; status: SharedStatus }
  | { outcome: "wrongCode" } | { outcome: "typo" } | { outcome: "teamCode" };
type SaveCode =
  | { outcome: "saved"; path: string } | { outcome: "cancelled" } | { outcome: "insideRepository" };
type SharedNoteRow = { id: string; title: string; createdAt: number; updatedAt: number };
type SharedNote = { id: string; title: string; text: string; version: string;
                    createdAt: number; updatedAt: number };
type Saved =
  | { outcome: "saved"; version: string }
  | { outcome: "savedAsCopy"; id: string; title: string; version: string }; // editor switches to it
type SharedTrashRow = { id: string; title: string; deletedAt: number };
type MovedIn = { id: string; sourceKept: boolean };   // sourceKept: the private note changed meanwhile
type MovedOut = { id: string; sourceKept: boolean };  // id: the new private note
```

Error codes (a plain string, never a text or a path): `not-allowed`, `invalid` (unknown scope,
label or heading), `not-repository`, `already-on`, `not-on`, `no-setup`, `locked`, `damaged`,
`newer-format`, `team-vault`, `vault-unconfirmed`, `not-found`, `unreadable`, `invalid-id`, `invalid-title`,
`too-large`, `unsafe-folder`, `keychain-unusable`, `keychain`, `busy`, `lock-unavailable`,
`changed`, `git`, `crypto`, `on-desktop` (moving a note that sits on the desktop), `clipboard`,
`not-a-path`, `task`, and the storage codes `denied`, `disk-full`, `io`.

`git` (amended 2026-11-30): git was found but could not be started or did not answer within its
time, also while the project is located (`--show-toplevel`, `worktree list`, the git common dir of
the folder and of the main worktree). It never stands for "no repository": `shared_status` then
fails with `git` instead of answering `unavailable`, and the window shows the passing line
`sharedNotes.errorGit` with "Try again" instead of hiding the "Shared" group. Only git that names
no repository or no usable common dir gives `unavailable`; nothing of a failed try is remembered.
A save that fails with `git` or `busy` writes nothing and is tried again by itself after 1, 2,
4, 8 and 16 s, then every 30 s (`sharedNotes.ts` `saveRetry`, as a team's `hangar-busy`); its
line says the text stays and is saved again (`sharedNotes.errorGitSave`,
`sharedNotes.errorBusySave`). Every other step keeps "Try again".

Event `shared-changed` to the notes area (`hub`), payload `{ folderKey: string }`: the shared
notes of a project another program changed (Hangar saved, `git pull`, a checkout). Watched are the
projects whose last `shared_status` found a `vault.json` (at most 32); one whose status is `off`
or `unavailable` is dropped. The poll runs with the private notes' watcher, once a second, over
`vault.json` and the note files (modification time and length); this app's own writes are left
out (each hold of the lock records the states it left), and a burst of changes gives one event
after a quiet second, or after three seconds of steady change. The window then calls
`shared_status` and `shared_list` again, and an open editor reads its note again.

Command line (added 2026-11-30 for Hangar's notes panel, its ADR 0037; contract in
[[local-channel]], "Command line"): `hangar-note open --shared --folder P --note ID` opens the
shared note ID (a UUID, any case, lower cased by `vault::format::check_id`) of the working folder
P on its page. A missing folder or note, an ID that is no UUID, a relative folder and a share or
device path are exit 2 (`cli::CliCommand::OpenShared`). P becomes "This project"; the notes area
gets the request `{ kind: "openShared", folderKey, id }` with P's scope key, never the path, and
acts by `sharedNotes.ts` `pendingOpenStep`: open shared notes open the page; locked ones show the
project with "Enter code" and open the note once unlocked there, unless the person moved to
another project meanwhile; off, a team's and every other state show the project with its line and
open nothing. A second start forwards it like every command. `install.json` lists the form as
`open-shared` in `commands`. The local channel's `/open` with `shared` is unchanged (it still
answers `"shared": "unavailable"`). `new` has no `--shared`: a shared note is created in the
notes area only.

A debug build keeps the key rings in memory only and never touches the keychain unless
`HANGAR_NOTE_REAL_KEYCHAIN=1` is set. A conflict copy (`resolved[].copy`) has an id derived from
the conflict, so the same conflict never yields two copies.
