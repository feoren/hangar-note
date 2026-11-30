---
title: "ADR 0023: Earlier versions of shared notes"
type: decision
status: accepted
superseded_by:
tags: [shared-notes, vault, team, history, storage, privacy, e2e, channel, ui, i18n]
sources: []
created: 2026-11-30
updated: 2026-11-30
---

# ADR 0023: Earlier versions of shared notes

## Context
Private notes have earlier versions since [[0019-earlier-versions]]: Hangar Note keeps the text a
save replaces in its own data folder, at most every ten minutes, always before a large deletion
and before a restore, and a change from outside when it reads it. Shared project notes, solo
([[0021-solo-vaults]]) and team ([[0022-team-vaults]]), had none: [[0021-solo-vaults]],
"Consequences", left them out because their plaintext would lie unencrypted in the data folder,
and said "a later decision may keep them sealed". [[0019-earlier-versions]], "Privacy", asks the
same: shared notes get no plaintext versions unless sealed like the notes themselves.

What shapes the design: the key ring of a solo vault is the most sensitive data the app holds and
is read from the keychain only when the person opens the vault ([[0021-solo-vaults]],
"Security"); a team vault's ring never leaves Hangar, which only transforms bytes on its channel
under rates and batch limits (Hangar's ADR 0036); every write below `.hangar/notes` follows
contract "shared-vault 1" (the lock in the git common dir, the version check against the bytes the
editor read); Hangar's seen ledger and its old-key rule decide which team texts count as known.

## Options

| Question | Option | Advantage | Disadvantage |
| --- | --- | --- | --- |
| What a version is | the plaintext, encrypted again with a key of Hangar Note's own | a list could show lines | a second key to keep, a second crypto format; for a team vault a key outside Hangar, against condition 6 of [[0002-hangar-notes-takeover]] |
| | the sealed `.note` file the save replaced, its exact bytes (chosen) | already encrypted with the vault's own key, so nothing new to protect; the note id and vault id are bound into the cipher, so a version opens only as its own note; no new format | showing one needs the ring (solo) or a Hangar call (team) |
| Where | beside the trash, `shared/<vault>/` | next to what belongs to the vault | a second tree with its own limits, switch and "Delete all" |
| | the private notes' tree, scope `shared-<vault id>` (chosen) | one tree, one lock, one switch, one "Delete all", one 256 MiB budget, the same untrusted-on-read rules; the scope name is the one of `meta.json` ([[0021-solo-vaults]], "Search and colors"), never one of a private scope | the history module learns a second kind of version |
| Team: opening a version | exclude team notes | no Hangar call | team notes, where a deletion by mistake costs most, get nothing |
| | `team/open` with the kept bytes (chosen) | Hangar's contract opens any `.note` bytes of a known folder's vault, `{ note, file }`, and answers the plaintext with `oldKey` and `seen` (Hangar's ADR 0036, `team/open`); Hangar Note reads and writes the files itself, Hangar only transforms bytes (condition 4) | each version is one call (each note id once per call); Hangar learns every file of the newest key it opens (see Decision) |
| Team: bringing one back | Hangar's `restore` seal | Hangar checks the old-key rule itself | keeps the version's times, title and old `updated`, so it would lose every later Git conflict and sort as old |
| | a `write` seal of the version's text under the note's title now (chosen) | the person's own edit, `updated` now, the same path as every save; Hangar applies its save rule | Hangar Note checks the old-key verdict itself, from the `team/open` a moment before |
| Orphans | remove versions of notes no longer listed, as the private notes do | less on disk | a note missing on the checked out branch is not gone (Git), and removing its versions would lose them on a branch switch |
| | keep them until the limits remove them (60 days, size) (chosen) | no loss across branches | sealed files of deleted notes stay up to 60 days |

## Decision

### Storage
- **Place:** the tree of [[0019-earlier-versions]] (`<data folder>/history/`, a development root's
  `history-dev-<hash>/`), scope folder `shared-<vault id>` (`vault::looks::scope_of`), then the note
  id: `history/shared-<vault>/<note id>/<millis>-<k>.note`. The kinds `e`, `c`, `r`, `o` as for
  private notes. A data folder inside a Hangar Drive sync root keeps no versions at all, as before.
- **Content:** the sealed file exactly as it was on disk, never its plaintext; the extension `.note`
  tells it from a private `.txt`, and each kind of call takes only its own kind of scope
  (`history::Space`: `general` or 32 hex digits is `Plain`, `shared-<32 hex>` is `Sealed`; the text
  calls `keep`, `list`, `read`, `read_note`, `before_save`, `carry_over` refuse a sealed scope, the
  sealed calls `keep_sealed`, `sealed`, `read_sealed`, `read_sealed_note`, `before_sealed_save`
  refuse a plain one with `invalid-id`). A sealed version is at most `MAX_FILE_LEN` (2 MiB).
- **One store:** `SharedNotes::with_history` gets the private notes' `HistoryStore`
  (`NotesService::history_handle`), so `.lock`, the switch `keepVersions`, the summary and "Delete
  all" of the settings, the limits (50 and 16 MiB per note, 60 days, 256 MiB in all) and the sweeps
  cover both. The start's clean up passes over `shared-` scopes: it can name no folder for them.
- **Orphans** stay until the limits remove them: a note missing on the checked out branch may exist
  on another, and a sealed file of a deleted note reveals nothing. A note restored from the trash
  under a new id keeps its versions under the old id (`carry_over` refuses a sealed scope): the id
  is bound into the encryption, so they could not open under the new one; they age out.

### When a version is kept
As [[0019-earlier-versions]], "When a version is made", with the sealed file in place of the text:
- **Saving** (`SharedNotes::save`, every editor's way: the page, a shared sticky note): the file
  the write replaced, which held the version the editor read (checked under `hangar-notes.lock`),
  after the write with every lock free. `history::plan_by` decides from the plaintexts the save
  already holds (it decrypts the file now before sealing): nothing when the old text was blank,
  always before a large deletion (`big_cut` of the two plaintexts, waiting 50 ms at most), else
  at most every 10 minutes (skipped while the tree is busy). A save kept as a copy replaces
  nothing.
- **Bringing one back:** the file now, always (`r`), before anything is written; a failure there
  writes nothing.
- **A change from outside:** `SharedNotes::read` (the page, a sticky note, a send) keeps a file
  whose SHA-256 differs from the one this app last read or wrote for the note in this run (`o`, at
  most every 10 minutes). This app's own writes (save, copy, create, rename, restore from the trash,
  re-encryption, bringing a version back) record their file; a conflict resolution does not, so a
  note it wrote may get one `o` version more.

### Opening a version
Only in memory, plaintexts in `Zeroizing` buffers; the answers serialise the text from them.
- **Solo:** with the ring this run holds (`SharedNotes::open_cached`); a vault not unlocked in this
  run answers `locked`, and the keychain is never read for a version (test
  `versions_never_read_the_keychain_and_stay_off_when_switched_off`). The list opens every version
  here for its line (`history::distinct_line`) and whether it holds the text now; one that does not
  open with the ring is left out (test `a_version_only_opens_as_its_own_note`: a version copied into
  another note's folder never opens).
- **Team:** through `team/open`, one file per call (Hangar takes each note id once per call), with
  the client's limits (one `team/open` at a time, `retryMs` held back, `hangar-busy` otherwise).
  The list costs one call (the text now) and shows no line per version: each would cost a call
  within Hangar's 120 a minute, beside the saves. `same` compares the files' SHA-256. Showing a
  version costs two calls, see the ledger below.
- **Hangar's seen ledger keeps one digest per note id** (Hangar's ADR 0036, format 2) and learns
  every file of the newest key `team/open` opens while `Open::scans_are_known()` holds. Opening an
  earlier version of the newest key would make it the note's last learned file, so the file now
  would count as unknown after the next key change and stay marked instead of being re-encrypted
  (the safe direction, but a mark nobody earned). So `versions::read` opens the note's file now once
  more right after a version that is not under an old key (`relearn`), and bringing one back opens
  the version first and the file now after it (after checking the file now against `expected`,
  so a changed note sends nothing). A failure of that second call is only logged; the
  mark it may leave is the safe direction. Residue: a file now that is itself under an old key is
  never learned again, so it loses its `seen` once a newer version of the newest key was opened;
  such a file exists only when someone wrote with an old key after a newer key existed.
- **Old keys:** a version Hangar marks `oldKey` whose bytes are not `seen` is shown with the line
  `versions.oldKey` and cannot be brought back (`old-key`), as Hangar refuses such a restore from
  its trash (ADR 0036, kind `restore`): its origin is uncertain. With the one-digest-per-note
  ledger this is every version written before the last key change, unless it was the note's last
  learned file.

### Bringing one back
`vault::versions::restore(folder, id, version, expected)`, the notes area only:
1. Switched off: `versions-off`. The version is read (`not-found`, `invalid-id`); a note on the
   desktop: `on-desktop` (its sticky note is its editor; the page says to close it there, since the
   notes area cannot take a shared note off the desktop).
2. The file now is read and checked against `expected` (`changed`, `not-found`) before anything
   goes to Hangar (security review N1); then the version is opened (team: `team/open`, `old-key` as
   above), a version text over `MAX_NOTE_BYTES` is `too-large` as for a save (security review I2),
   and the file now is opened after it. The same text writes nothing (test
   `a_team_version_is_not_sent_to_hangar_for_a_changed_note_nor_restored_too_large`).
3. The file now is kept (`r`); a failure writes nothing.
4. The version's text under the note's title now, `updated` now (`store::touch`), sealed outside
   the lock: solo with the ring's newest key, team by a `write` seal through Hangar (its save rule:
   `renewing`, `stale`, never a fallback). Then under `hangar-notes.lock` the file is checked
   against `expected` again and written; a change meanwhile is `changed`, never a copy.
5. The answer is the note as written (`SharedNote`); the page opens it.

### Interface
- The shared note's page gains "Earlier versions" in its "…" menu (clock icon, as for a private
  note): the page saves first (`leaveFor`), then the versions show on the private notes' page
  (`VersionsPage.tsx`, view `sharedVersions`), fed by a `VersionsSource`. A team's rows have no
  line; a team version under an unknown old key shows `versions.oldKey` above the comparison and no
  button. "Back" and Escape return to the note's page; a version brought back opens there with the
  notice `versions.restored`; `changed` reloads the versions with `versions.changed`. Other errors
  as the shared notes say them (`sharedVersionErrorKey`).
- A shared sticky note gets no "Earlier versions": its capability stays as it is; the page is
  reached from the notes area.
- No key combination (the menu keys reach the item, as for private notes).
- Texts: `versions.oldKey`, `versions.onDesktopShared` and one sentence more in
  `settings.keepVersionsHint` ("Versions of shared notes stay encrypted. Versions of deleted shared
  notes stay up to 60 days; "Delete all earlier versions" removes them at once.") in the twelve
  languages.

### Commands
Only `hub`, capability `shared-notes`, the window names a project by its scope key only:

| Command | Arguments | Answer |
| --- | --- | --- |
| `shared_versions` | `folderKey, id` | `{ title, text, version, onDesktop, enabled, versions: VersionRow[] }`, `preview` `null` for a team |
| `shared_read_version` | `folderKey, id, version` | `{ text, oldKey }` |
| `shared_restore_version` | `folderKey, id, version, expected` | `SharedNote` |

`VersionRow.preview` becomes `string | null` for private notes too (always a string there). Error
codes: those of the shared notes, plus `versions-off`, `on-desktop` and `old-key`
(`VaultError::OldKey`, the code Hangar's refusal already had).

## Consequences
- Shared notes, solo and team, get the safety net of private notes without any plaintext on disk:
  a version is a file the repository held, encrypted with the vault's key, readable only by who can
  open the vault. Who reads the data folder learns the note ids, the times and sizes of the
  versions, as the history tree already shows for private notes.
- A solo version can be read only while its vault is unlocked in this run; a team version only
  while Hangar runs and knows the folder.
- After a key change every earlier team version shows but cannot be brought back (old key, not
  seen): the price of Hangar's one-digest ledger. Copying text out of the preview stays possible.
- A save of a team note keeps its version without a Hangar call (the save opens the file now
  anyway); the page of versions costs one `team/open`, each version shown two.
- Versions of deleted or moved shared notes and of absorbed vaults stay until 60 days pass or the
  size limits remove them; "Delete all" removes them at once. The settings' hint says so (security
  review N2); there is no clean up per vault.
- An older build ignores `shared-` scopes and `.note` files in the tree; its sweep looks only at
  scope names it knows, so it never removes them, and its "Delete all" leaves them too (security
  review I1): only this build or a later one removes shared versions.
- Hand checks after building (no app was started for this work):
  - Solo: type in a shared note, select all and delete, save: "Earlier versions" in the page's menu
    shows "Before a large deletion"; bring it back; the version "Before restoring" undoes it.
  - Team, with Hangar running: the same; after a key change in Hangar the earlier versions show the
    old-key line and no button.
  - Change a shared note in Hangar while Hangar Note shows it: a version "Changed in another app".
  - Settings: the count includes shared versions; "Delete all" removes them; switched off, nothing
    new is kept and nothing is brought back.
  - `%LOCALAPPDATA%\com.feoren.hangar-note\history\shared-<vault>\` holds only `<id>\<ms>-<k>.note`
    files that start with `hangar-note 1`, and no plaintext.
  > [!note] Ledger confirmed in Hangar's code
  > Hangar's `seen.rs` (Hangar `main` at `47c610e`, its unit tests, checked by Hangar's side on
  > 2026-11-30) keeps one entry per note id; `team/open` of older bytes under the newest key
  > replaces it and opening the file now again restores it; both in one call is a `bad-request`
  > (each id once). Versions under an old key are never learned (`oldKey: true`, ledger
  > untouched). Between the two calls the file now is not in the ledger: a `reseal` from it gets
  > `409 not-seen`, which `reseal_known` skips without marking the file unreadable or lost (the
  > next status round tries again), and a `reseal` from the old version would pass, so the
  > versions page never offers a `reseal`: bringing one back is always a `write` seal. Not run
  > live (Hangar's test host is gone); the fake Hangar of the tests keeps a set of digests, and
  > the test checks that the file now is the last file sent.

## Evidence
- Code: `crates/hangar-note-core/src/history.rs` (`Space`, `plan_by`, `keep_sealed`, `sealed`,
  `read_sealed`, `read_sealed_note`, `before_sealed_save`, tests
  `a_shared_notes_versions_are_its_sealed_files`, `a_shared_notes_versions_follow_the_plan_and_the_limits`),
  `vault/versions.rs` (`list`, `read`, `relearn`, `restore`, the hooks `wrote`, `noticed`,
  `kept_before_save`), `vault/store.rs` (`with_history`, `open_cached`, the hooks in `save`,
  `read`, `create`, `rename`, `restore`), `vault/team.rs` (`restore` answers the file,
  `reseal_known` records it), `vault/versions_tests.rs`, `vault/team_tests.rs`
  (`a_team_notes_versions_open_through_hangar_and_come_back_by_a_write`,
  `a_team_version_under_an_unknown_old_key_is_shown_but_never_restored`), `service.rs`
  (`history_handle`); `src-tauri/src/shared.rs` (`shared_versions`, `shared_read_version`,
  `shared_restore_version`, `open_store`, `manage`), `lib.rs`, `windows.rs`, `build.rs`,
  `capabilities/shared-notes.json`; `src/VersionsPage.tsx` (`VersionsSource`, `privateVersions`),
  `src/useSharedNotes.tsx`, `src/SharedPage.tsx`, `src/sharedNotes.ts`
  (`parseSharedVersions`, `parseVersionText`, `sharedVersionErrorKey`), `src/sharedApi.ts`,
  `src/NotesArea.tsx`, `src/useNotesArea.tsx`.
- Hangar's ADR 0036 (read 2026-11-30): `team/open` takes `{ note, file }` with any `.note` bytes, 1
  to 64 entries with each id once, answers `plain`, `oldKey`, `seen` after its recording, and
  learns a file of the newest key when `Open::scans_are_known()` holds; the ledger keeps the last
  digest per note id (format `hangar-seen 2`; confirmed in Hangar's `seen.rs` at `main` `47c610e`,
  2026-11-30); `restore` refuses a file under an old key that is
  not in the ledger; rates 120 `team/open` a minute; Hangar Note reads and writes the files itself.
- Checked on 2026-11-30 in the README harness (`tools/readme-shots`, check scenes
  `shared-versions` and `shared-versions-team`, `--out` under `tests/.tmp`, headless Edge, 1296
  px): the solo page with lines, the comparison and the button; the team page without lines, the
  old-key line and no button, in English and German, light and dark. Images deleted after viewing.
