---
title: Team routes of the local channel (contract draft for Hangar)
type: synthesis
tags: [contract, ipc, team, e2e, security]
sources: []
created: 2026-11-30
updated: 2026-11-30
---

# Team routes of the local channel: `team/status`, `team/open`, `team/seal`

> [!warning] Superseded
> This draft was the input for Hangar's ADR 0036 ("Team routes for Hangar Note"), which answers its
> ten questions on the same numbering, folds in Hangar Note's security review and is the binding
> contract, agreed by both sides on 2026-11-30. Where this page and Hangar's ADR 0036 differ, ADR
> 0036 wins (among others: `team/seal` rate 120 per minute with at most 60 `reseal`, 409 instead
> of 422, `unknown-folder` for unknown folders, `from: true` and `not-old`, `retryMs`, an empty
> `by` without a display name, `team-changed` in `events`, the fail-closed `lock-unavailable` of
> "shared-vault 1"). The page is kept as the record of the draft.

Status: **draft by Hangar Note, superseded (see above), not built on either side.** Hangar
serves these routes on its own channel ([[local-channel]], "Hangar's side (phase 2)"); Hangar Note
is the client. Every rule of "HTTP" and "Server proof" in [[local-channel]] applies with the roles
of phase 2 (Hangar's proof label `hangar-app-channel-server`), except where this page says
otherwise. Binding input: the five conditions agreed with Hangar on 2026-11-26
([[0002-hangar-notes-takeover]], "Team notes") and Hangar's ADR 0006 (shared project notes,
including "Old keys after a removal"). There is no `team/ring`; the notes key ring never leaves
Hangar's process.

The other team routes ADR 0002 names (`team/enable`, `team/link`, `team/to-team`) and the event
`team-changed` are not part of this page (see "Open questions").

## What Hangar has today (read in Hangar's code on 2026-11-30)
References are paths in Hangar's repository, line numbers of that day.

- **Note file.** `crates/hangar-team-crypto/src/notes.rs`: a `.note` is two ASCII lines,
  `hangar-note 1 <key id, 16 hex>` and the base64url body without padding (nonce and ciphertext),
  each ended by LF (`seal_note`, :541 to :573; `BASE64URL_NOPAD` :571, :591). `MAX_FILE_LEN` is
  2 MiB (:94), `MAX_PLAINTEXT` 1 MiB + 64 KiB (:92). The note id (a canonical lower case UUID,
  `is_note_id` :438) and the vault id are bound into the cipher, so a file opens only under its
  own id and vault (`open_note` :577). `seal_note` always takes `ring.newest()` (:552).
  Errors: `Malformed`, `NewerFormat`, `UnknownKey`, `Decrypt`, `NoteId`, `TooLarge` (:102).
- **Plaintext.** `src-tauri/src/project_notes.rs`: one JSON line `{"v":1,"title","created",
  "updated","by"}` (`NoteMeta` :354, times in Unix ms, `by` the last editor's display name in team
  mode), LF, then the Markdown (`encode_plain` :378, `decode_plain` :388; a title the app would
  refuse is shown as "untitled", a `v` above 1 is `NewerFormat`). Markdown at most 1 MiB
  (`src-tauri/src/notes.rs:65` `MAX_NOTE_BYTES`), titles at most 200 characters (:67).
- **Old key.** A team note sealed with any key but the ring's newest (`Open::is_old`,
  `project_notes.rs:662`); `list_notes` reports it as `oldKey` (:1966). A solo vault has no old
  key.
- **Seen ledger.** `src-tauri/src/project_notes/seen.rs` (:1 to :15): per vault the SHA-256 of
  whole note files this computer knew while their key was the newest, in Hangar's app data
  (`notes/shared/<vault id>/seen`), at most 20 000 entries (:30). Learned from Hangar's own writes
  (`write_plain` :1837), from scans of files under the newest key while
  `Open::scans_are_known` holds (team: this run verified the log and saving is not refused,
  :668; `scan_known` :1869), and for conflict copies and restores under the rules below.
  Re-encryption under the newest key happens only for old files whose exact bytes are in the
  ledger (`reseal_known` :1889 to :1943); it keeps the plaintext unchanged, `by` included.
- **Save rule.** `src-tauri/src/project_notes/team.rs:9` to :14 and `team_ring` :221: `stale` is
  true when the verified log names an urgent rotation or a newer epoch than the one the newest key
  was confirmed under (`fresh`); without a verified log in this run, the decision stored in the
  keychain cache holds (:252 to :255). `verified` is true when this run verified the log (:273).
  `Open::check_writable` refuses every write while `stale` (:487, `ProjectNotesError::Renewing`
  `project_notes.rs:108`). The window shows it as `renewing` (`SharedStatus::Unlocked`
  `project_notes.rs:233`).
- **Every seal sets `by`** to the person's display name in a team vault (`seal_plain`
  `project_notes.rs:1846` to :1865), also for conflict copies (:1392 to :1407) and restores under
  a new id (:2136 to :2152); only the re-encryption keeps the old `by`.
- **Access.** A team vault opens only for a team of this person that links this clone (root
  commit and a linked folder resolving to the same main worktree, `team.rs:160`, `open_team`
  :278); otherwise `LockReason` `team`, `link`, `waiting`, `oldServer` (`project_notes.rs:180`).
  `manager` (owner or admin) comes from the team view (`team.rs:61`). Folders must be absolute
  and not a network or device path (`folder_path` `project_notes.rs:876`).
- `src-tauri/src/team_share.rs` covers presence and claims only; it holds nothing for notes.
- Hangar's channel today: body limit 64 KiB for every route, `team/...` answers `unknown-route`
  (Hangar's ADR 0035, "HTTP").

## Common rules for the three routes
- **Scope.** `teamToken` only; `token` gets `unauthorized` (401). Hello and request on one
  connection, as for every route (condition 5).
- **Encoding.** Binary content travels as **base64url without padding** (RFC 4648 section 5,
  alphabet `A-Z a-z 0-9 - _`, no `=`), the encoding the `.note` body already uses. The channel
  had no binary field before these routes; this is its first. A string with padding, another
  alphabet, white space or trailing bits that are not zero is `invalid`. Two fields use it:
  - `file`: the exact bytes of a `.note` file. Not sent as a JSON string, because the seen ledger
    hashes the exact bytes (a CR before LF is tolerated by the format and must survive) and a
    file that is not UTF-8 must still reach Hangar's verdict.
  - `plain`: the exact plaintext bytes (meta line, LF, Markdown). Bounded at 4/3 of its size,
    where a JSON string of control characters could grow sixfold; both sides already have the
    encoder and decoder of the plaintext (Hangar Note needs them for solo vaults).
- **Vault and folder** (condition 4). Every request names `folder` (absolute path of a working
  folder) and, for `team/open` and `team/seal`, `vault` (32 lower case hex). Hangar resolves the
  folder's main worktree as it does today, reads `vault.json` there and answers only for a team
  vault of a team of this person that links this clone. Hangar never reads, lists or writes a
  `.note` file for these routes; it reads `vault.json` and asks Git for the root commit, as
  today. Hangar Note reads and writes every `.note` file itself.
- **Note ids** are canonical lower case UUIDs (`is_note_id`); Hangar Note takes them from the
  file name and makes new ones as UUID v4.
- **Answers** carry `version: 1`, errors `{ version: 1, error: <code> }` as everywhere in the
  channel, all with the proof. Unknown fields in a request are `bad-request` (400), as on both
  channels; Hangar Note ignores fields it does not know in an answer.
- **Body limits** (checked before the body is read): `team/status` 64 KiB; `team/open` and
  `team/seal` 4 MiB each way. Derivation: 2 MiB of `.note` bytes are 2 796 203 base64url
  characters, `MAX_PLAINTEXT` (1 114 112 bytes) is 1 485 483; the rest is JSON framing. Hangar
  Note's client accepts answers up to the same limits and refuses longer ones as `invalid`.
- **Rate** (condition 3, numbers proposed by Hangar Note): team routes share a budget of their
  own, separate from `send`. At most 2 team requests in progress at once (a third: 503 `busy`);
  within 60 s at most 60 `team/status`, 120 `team/open` and 60 `team/seal` that passed every
  check; a `busy` refusal does not count. 120 `team/open` of 64 notes cover 7 680 notes a minute,
  above a full vault (5 000 notes, `MAX_NOTES` `project_notes.rs:80`).

## `team/status`
**Purpose:** what the team area shows for a working folder and whether saving is allowed. Never
key material, never an epoch, never a path.

Request:
```json
{ "version": 1, "folder": "C:\\work\\project" }
```

Answer 200:
```json
{
  "version": 1,
  "revision": 1,
  "state": "unlocked",
  "vault": "00112233445566778899aabbccddeeff",
  "save": "ok",
  "verified": true,
  "manager": false,
  "linked": true
}
```

| Field | Type | Meaning |
|---|---|---|
| `revision` | integer | revision of the team routes; 1 for this page. A later additive change raises it, and Hangar Note sends a new optional field only once it saw the higher revision (unknown fields are `bad-request`). |
| `state` | string | `unavailable` (no Git repository), `off` (no `vault.json`), `solo` (a solo vault: Hangar Note handles it itself and calls no other team route for it), `newerFormat`, `damaged`, `locked`, `unlocked` |
| `reason` | string | only with `locked`: `team` (a team this person is not in), `link` (this clone is not linked), `waiting` (no key here yet), `oldServer` (relay of protocol version 1); the values of `LockReason` |
| `vault` | string or `null` | 32 lower case hex of `vault.json` for `solo`, `locked` and `unlocked`, else `null`. The id is plaintext in the repository already. |
| `save` | string | only with `unlocked`: `ok`, `renewing` (this run's verified log refuses saving: `stale` and `verified`), `stale` (no verified log in this run and the decision stored with the keychain cache refuses saving: `stale` and not `verified`) |
| `verified` | boolean | only with `unlocked`: this run verified the team's log (`TeamRing::verified`) |
| `manager` | boolean | this device's person is owner or admin of the team (`TeamNotes::manager`); `false` without a team |
| `linked` | boolean | the team links this clone (`TeamNotes::linked`); `false` without a team |

Errors: `invalid` (400) for a `folder` that is not absolute, holds a control character or `..`,
or is a share, device, verbatim or WSL path; `bad-request`, `unsupported-version`, `busy`,
`internal` as in the common rules. A folder Hangar does not know as linked still gets an answer
(`locked` with `link`, or `off`), since the team area needs it to offer "Link this folder".

Hangar Note calls it when the team area of a folder is shown, when its window gets the focus,
every 30 s while `save` is not `ok` or `state` is `locked` with `waiting`, and after a
`renewing`, `stale`, `vault-changed` or `not-linked` refusal.

## `team/open`
**Purpose:** decrypt up to 64 `.note` files of one vault that Hangar Note read itself, with
ADR 0006's verdict for each (condition 1).

Request:
```json
{
  "version": 1,
  "folder": "C:\\work\\project",
  "vault": "00112233445566778899aabbccddeeff",
  "notes": [
    { "note": "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b", "file": "aGFuZ2FyLW5vdGUgMSAz..." }
  ]
}
```
`notes` holds 1 to 64 entries, each id at most once. The decoded files together hold at most
`MAX_FILE_LEN` (2 MiB): that is the size limit of condition 3, the `.note` maximum per call, and a
single file over it is refused before any is opened.

Answer 200, one result per entry in the order of the request:
```json
{
  "version": 1,
  "results": [
    {
      "note": "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b",
      "plain": "eyJ2IjoxLCJ0aXRsZSI6IlBsYW4i...",
      "oldKey": false,
      "seen": true
    },
    { "note": "1f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b", "error": "unknown-key" }
  ]
}
```

| Field | Type | Meaning |
|---|---|---|
| `plain` | string, base64url | the plaintext as `open_note` returns it, unchanged; Hangar Note parses the meta line itself by `decode_plain`'s rules |
| `oldKey` | boolean | sealed with a key other than the team ring's newest (`Open::is_old`) |
| `seen` | boolean | the SHA-256 of the exact `file` bytes is in the vault's seen ledger **after** this call |
| `error` | string | instead of the three above: `unreadable` (malformed, does not decrypt, or not this note id or vault), `newer-format` (header names a format above 1), `unknown-key` (the ring has no key of that id: a key not yet here, or not this team's) |

**Ledger learning** (the rule of `scan_known`): a file that opened under the newest key is added
to the ledger when `Open::scans_are_known` holds; a file under an old key is never learned from
`team/open`. Opening needs no save permission: reading always goes on, also while `save` is
`renewing` or `stale`.

Errors for the whole call: `invalid` (400: folder, vault or note id malformed, an id twice, more
than 64 entries, bad base64url), `too-large` (413: more than 2 MiB decoded, or the body over its
limit), `unknown-vault` (404: no Git repository or no `vault.json` at the folder),
`vault-changed` (409: `vault.json` names another vault than `vault`), `not-team` (409: a solo
vault), `not-member`, `not-linked`, `waiting`, `old-server` (409: the `LockReason`s), `damaged`
(409: `vault.json` unreadable), `newer-format` (409: `vault.json` of a newer format), and the
common `bad-request`, `unauthorized`, `unsupported-version`, `busy` (503), `internal` (500).

**Hangar Note honours the verdict** (condition 1): a note with `oldKey` carries the mark in the
list ("Old key, origin uncertain") and one quiet line when open; before "Send to Hangar"
([[0020-send-to-hangar]]) and before moving it to the private notes it asks first, with Cancel and
"Send anyway" or "Move anyway", as Hangar does today. Saving such a note (an edit or a rename) is
the person's own write and clears the mark. A note with `oldKey` and `seen` may be re-encrypted
with `team/seal` kind `reseal` (below), one at a time, only while `save` is `ok`.

## `team/seal`
**Purpose:** encrypt under the ring's newest key, always, and only while Hangar's save rule allows
it (condition 2). Hangar answers the bytes of the new `.note`; Hangar Note writes the file.

Request, one of four kinds:
```json
{
  "version": 1,
  "folder": "C:\\work\\project",
  "vault": "00112233445566778899aabbccddeeff",
  "kind": "write",
  "note": "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b",
  "plain": "eyJ2IjoxLCJ0aXRsZSI6IlBsYW4i..."
}
```

| `kind` | Fields | Used for | Hangar does |
|---|---|---|---|
| `write` | `note`, `plain` | a new note, an edit, a rename: the person's own write | checks `plain` (below), sets `by` to the person's display name, seals, learns the new file |
| `copy` | `note` (new id), `from: { note, file }`, `title` | the copy of a Git conflict's other side | opens `from`; refuses `old-key` when `from` is under an old key (an old side is never the copy, `resolve_marked` `project_notes.rs:453`); replaces the title, sets `by`, seals under `note`; learns the new file only while `Open::scans_are_known` holds (:1400 to :1407) |
| `restore` | `note` (new id), `from: { note, file }` | restoring a trashed note whose id is taken again | opens `from`; refuses `old-key` when it is under an old key and not in the ledger (`restore_note` :2136 to :2142); sets `by`, seals under `note`; learns the new file when `from` was in the ledger or `Open::scans_are_known` holds |
| `reseal` | `from: { note, file }` | moving a known note off an old key | refuses `invalid` when `from` is not under an old key and `not-seen` when its bytes are not in the ledger; seals the plaintext unchanged (`by` included) under the same id; learns the new file (`reseal_known` :1889) |

A restore under the note's own id needs no call: Hangar Note writes the trashed bytes back
unchanged, and the mark stays.

**Checks on `plain`** (kind `write`): the meta line parses with exactly the fields `v`, `title`,
`created`, `updated`, `by`; `v` is 1; `title` passes Hangar's title rule unchanged
(`notes::validate_title`, not replaced by "untitled"); `created` and `updated` are non-negative
integers; the Markdown is UTF-8 of at most `MAX_NOTE_BYTES` (1 MiB); the whole at most
`MAX_PLAINTEXT`. Hangar Note sends `by` as `""`; Hangar replaces it. `title` for kind `copy`
follows the same title rule.

**Order of checks:** body, scope and version as everywhere; then `invalid`; then vault and access
(`unknown-vault`, `vault-changed`, `not-team`, the lock codes, `damaged`, `newer-format`); then the
save rule (`renewing`, `stale`), before `from` is opened; then `from` (`unreadable`,
`newer-format`, `unknown-key` as in `team/open`, status 422) and the ledger (`old-key`,
`not-seen`); then the rate (`busy`).

Answer 200:
```json
{ "version": 1, "note": "0f8e2c1a-5b6d-4e7f-8a9b-0c1d2e3f4a5b", "file": "aGFuZ2FyLW5vdGUgMSAz...", "by": "Ada" }
```
`file` is the new `.note` (base64url of its bytes), `note` its id, `by` the editor name Hangar put
into it (team members see it anyway). **No fallback:** Hangar never seals with an older key and
never answers 200 without having applied the save rule.

Error codes beyond those of `team/open`:

| Code | Status | When |
|---|---|---|
| `renewing` | 409 | the save rule refuses and this run verified the log (`save: "renewing"`) |
| `stale` | 409 | the save rule refuses on the decision stored with the cache, no verified log in this run (`save: "stale"`) |
| `old-key` | 409 | kind `copy` from an old key, or kind `restore` from an old key not in the ledger |
| `not-seen` | 409 | kind `reseal` of a file whose bytes are not in the ledger |
| `unreadable`, `newer-format`, `unknown-key` | 422 | `from` does not open |
| `too-large` | 413 | Markdown over 1 MiB, plaintext over `MAX_PLAINTEXT`, `from` over 2 MiB, body over 4 MiB |

### What Hangar Note does with the answer
- It decodes `file` and checks it before writing: at most 2 MiB, two lines, header
  `hangar-note 1 <16 hex>`; anything else is `invalid` and nothing is written.
- It writes the file itself, atomically, under its own lock of the notes folder, only if the file
  on disk is still the version it opened (else `changed`, as in finding B8 of
  [[0002-hangar-notes-takeover]]), never through a link, never outside `.hangar/notes/` of the
  folder's main worktree.
- A seal that got no proven answer wrote nothing: the file is Hangar Note's to write. Trying again
  is safe; an unused `file` is never written later.

## What Hangar Note does on each error

| Code | Shown to the person | Text in the editor | Next step |
|---|---|---|---|
| not reachable (no proven hello) | "Start Hangar to open your team notes." in the team area | stays, "Not saved" | `team/status` again when the window gets the focus |
| not delivered (no proven answer) | "Not saved" | stays | retry once after 2 s, then by hand |
| `unknown-route` (404, proven) | "Update Hangar to use team notes here." | stays, "Not saved" | none; checked again on the next start of Hangar |
| `busy` (503) | "Saving..." while retrying, never "lost" | stays | retry after 1, 2, 4, 8, 16 s, then every 30 s; "Not saved" only after 60 s without success |
| `renewing` | "Not saved: waiting for an owner or admin to renew the notes key." | stays, editable | the notes of the vault turn read only with that line; saved once `team/status` says `save: "ok"` |
| `stale` | "Not saved: Hangar has not reached your team yet." | stays, editable | as `renewing` |
| `vault-changed`, `unknown-vault`, `not-team` | "The shared notes of this folder changed." | stays, "Not saved" | `team/status` again, then the list is read again |
| `not-member`, `not-linked`, `waiting`, `old-server`, `damaged`, `newer-format` (vault) | the line of that state in the team area | stays, "Not saved" | `team/status` again |
| `unreadable`, `unknown-key`, `newer-format` (one note) | the note is listed as unreadable, as Hangar counts `unreadable` today | none | none |
| `old-key` | "Not restored: this note was written with an old key and the same note is back in the folder. Delete that one first." (restore); a conflict copy from an old side is a bug in Hangar Note's resolution and is logged by code | stays | none |
| `not-seen` | nothing (the note keeps its mark) | none | none |
| `too-large` | "Too long to save" with the limit | stays | none |
| `invalid`, `bad-request`, `unsupported-version`, `internal` | "Not saved" | stays | logged by code only |

"Stays" means: the text is never dropped, never cut, and the editor keeps the same "not saved"
handling as for any other failed save (condition 2).

## Security boundaries
- **Paths.** The only path that crosses the channel is the `folder` Hangar Note sends; Hangar
  checks it as `folder_path` does and answers for it only within the rules of "Vault and folder".
  No answer carries a path, not even the main worktree. Hangar opens no `.note` file for these
  routes and so cannot be made to read an arbitrary file.
- **No key material in answers:** no ring, no key, no keychain text, no epoch, no ledger digest.
  The key id of a note is in its plaintext header already and is not repeated.
- **Plaintext in memory.** On both sides the decoded `plain`, the request and answer bodies that
  hold it and the base64url text are kept in `Zeroizing` buffers of their final size (as `to_json_wiped`
  and `WipingReader` of finding B5 in [[local-channel]]), never shown by `Debug`, never logged;
  Hangar logs no request at all (Hangar's ADR 0035, "HTTP").
- **Residual risk, accepted as for `send`:** any process of the same user can read
  `endpoint.json`, and with `teamToken` it can open every team note of a linked folder and seal
  text under the newest key. Such a process can already read the repository, Hangar Note's open
  editors and in most setups the keychain of the same user. The separate team token keeps the
  notes token (`search`, `create`) from ever opening or sealing a team note.
- **Same seal, same rules:** every seal goes through Hangar's `check_writable` and `seal_note`,
  so a same-user program gains no way to write with an old key.

## Versioning
- The routes belong to contract 1 and are additive: a Hangar without them answers
  `unknown-route` (404) with the proof, and Hangar Note says "Update Hangar". Body `version` other
  than 1 is `unsupported-version`.
- `revision` in `team/status` names the revision of these routes. A breaking change gets new
  route names (`team/open2`), never a changed meaning of an existing field.
- Known answers for at least one 200 and one refusal of each route are pinned in both
  repositories before either side ships, as for `send`.

## Open questions to Hangar
1. **`renewing` and `stale`.** Hangar's rule has one flag (`TeamRing::stale`); this page splits
   the refusal by `verified`. Agreed? And does condition 2's "the ring is not fresh" mean exactly
   this, or should Hangar also refuse while no verified log exists in this run and the cache says
   saving is fine (today that write goes through, by design for offline work, ADR 0006 section 4)?
2. **Batches in `team/open`:** 64 notes, together at most 2 MiB, as the reading of condition 3's
   "size limit per call". Without batches a full vault needs 5 000 calls, each with its own hello.
3. **Body limits:** 4 MiB for `team/open` and `team/seal` instead of the 64 KiB of every route
   today (Hangar's ADR 0035, "HTTP").
4. **Rate numbers:** 2 at once; 60, 120 and 60 a minute. Hangar Note saves at most once a second
   per note.
5. **The kinds `copy`, `restore`, `reseal`.** Needed so the ledger keeps ADR 0006's rules once
   Hangar Note writes the files. Is the restore rule ("known if `from` was known or a scan would
   count it") also wanted for conflict copies, or exactly as today (only where a scan would count
   it)? This page keeps today's rules.
6. **Two writers of `.hangar/notes`.** Hangar's own `shared_notes_status` resolves Git conflicts
   and re-encrypts known old notes in place (`project_notes.rs:1380` to :1410, :1889). Once Hangar
   Note writes team notes, which side does that, and how does Hangar stop writing a vault's files
   while Hangar Note handles it (until phase 4 removes Hangar's notes UI)?
7. **`team-changed`:** an event kind without data in `events`, sent when what `team/status`
   answers may have changed (link, key, save rule), so Hangar Note can stop polling every 30 s?
8. **"Known folders":** this page reads condition 4 as "a team vault of a team of this person
   that links this clone". Should `team/status` also stay closed for folders without a link
   (then the team area cannot offer "Link this folder")?
9. **`by` in the answer of `team/seal`:** fine to return the display name?
10. **Titles Hangar would refuse:** Hangar Note shows its own "Note" for them when parsing `plain`;
    Hangar sends the plaintext unchanged. Agreed?

> [!question] Unverified
> - That `team/status`, which calls Git (main worktree, root commit) as the window's status does
>   today, answers quickly enough for a large repository; Hangar Note waits at most 15 s.
> - That `vault.json` read by Hangar and the files read by Hangar Note can be out of step only
>   through a checkout in between, which `vault-changed` and the version check before the write
>   cover.
> - That 120 `team/open` a minute keep the CPU of Hangar calm: XChaCha20-Poly1305 over 2 MiB per
>   call was not measured.
