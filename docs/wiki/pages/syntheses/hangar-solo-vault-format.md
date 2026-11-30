---
title: Hangar's shared project notes in solo mode (format as built)
type: synthesis
tags: [hangar, shared-notes, vault, e2e, keychain, git, format]
sources: []
created: 2026-11-30
updated: 2026-11-30
---

# Hangar's shared project notes in solo mode (format as built)

Read from Hangar's code at commit `eedbfa40224dbcd0c1970cc9b34a1b05793e4491` (2026-11-30); the last
commit touching the crypto crate or `project_notes` is `07b520c3ec8787a985c263109c147c62192d3d38`.
Paths below are in the Hangar repository: `PN` = `src-tauri/src/project_notes.rs`,
`CN` = `crates/hangar-team-crypto/src/notes.rs`. Hangar's decision is its ADR 0006. This page is
the build template for [[0021-solo-vaults]].

## Folder layout

```text
<main worktree>/.hangar/notes/
  .gitattributes   "* -text -diff -merge\n"              (PN:65-66)
  README.md        fixed text, no project data           (PN:64, 67-71)
  vault.json       vault header                          (PN:58)
  <uuid>.note      one sealed file per note              (PN:73, PN:768-770)
```

- `README.md` exactly: `# Encrypted Hangar project notes\n\nEach `.note` file in this folder is one
  note written in Hangar, encrypted end to end. Hangar opens them with a key kept on your computer,
  or with the notes recovery code on another computer. Titles, texts and times are inside the
  encryption; editing these files by hand makes a note unreadable.\n` (one paragraph, no line breaks
  inside).
- `.gitattributes` and `README.md` are written only when missing, atomically (PN:1644-1649).
- `.gitignore` is never touched; `git check-ignore -q -- .hangar/notes/vault.json` is reported as
  `ignored` (PN:1174-1186).
- Note file names: exactly `<36 char lower case UUID>.note`, no subfolders; `is_note_id` (CN:438-445)
  checks length 36, `-` at 8/13/18/23, else `[0-9a-f]`, no v4 check. New ids: UUID v4. Incoming
  ids are lower cased first (PN:1945-1952).
- Atomic writes: temp file `.<name cut to 64 bytes>.<pid>.<n>.tmp` in the same folder, then rename
  (`src-tauri/src/persist.rs:652-725`).
- **Main worktree** (`locate`, PN:887-942): `git rev-parse --show-toplevel` gives `top`;
  `git worktree list --porcelain` in `top`, the first `worktree <path>` block unless it holds `bare`
  (PN:544-557). It counts only if it is a directory, `<main>/.git` exists, the git dir is local
  text (no share) and `git rev-parse --path-format=absolute --git-common-dir` canonicalizes equal
  for `top` and `main`; otherwise `top` is used. Cached per folder. The folder must be absolute and
  neither a network nor a device path (PN:876-882).
- **Folder safety** (PN:789-815): `.hangar` and `.hangar/notes` are real directories
  (`symlink_metadata`), and `canonicalize(.hangar/notes)` starts with `canonicalize(root)`
  (catches junctions); else `UnsafeFolder`.
- **Git calls** run without repository hooks (`core.hooksPath=<git.exe>`,
  `hook.<event>.enabled=false`), with `core.fsmonitor=false`, `GIT_OPTIONAL_LOCKS=0`,
  `GIT_NO_LAZY_FETCH=1`, `GIT_ALLOW_PROTOCOL=none` (`src-tauri/src/git.rs:463-517`); clean and smudge
  filters neutralized with `-c filter.<name>.clean= ... required=false` (git.rs:985-1030); timeout
  10 s (git.rs:30).

## vault.json

Read by hand from `serde_json::Value` (PN:300-331), unknown keys tolerated; written from a format
string (PN:334-347), UTF-8, LF, fixed order, two space indent, trailing newline:

```text
{\n  "format": 1,\n  "vault": "<32 lc hex>",\n  "mode": "solo",\n  "codeSlot": "<base64url no pad>"\n}\n
{\n  "format": 1,\n  "vault": "<32 lc hex>",\n  "mode": "team",\n  "team": "<16 lc hex>"\n}\n
```

| Field | Rule | Error |
| --- | --- | --- |
| whole file | at most 64 KiB, a JSON object | `Damaged` |
| `format` | `as_u64 == 1` | above 1: `Newer`; missing, 0, not u64 (`1.0`): `Damaged` |
| `vault` | exactly 32 lower case hex | `Damaged` |
| `mode` | `solo` needs a non empty string `codeSlot`; `team` needs `team` as 16 lower case hex | other value: `Newer`; missing: `Damaged` |

Created with `create_new(true)`, `write_all`, `sync_all` (never overwrites a foreign vault;
`AlreadyExists` becomes `AlreadyOn`, PN:1650-1663). Replaced atomically only when solo turns team
or on conflict resolution. Exact expected string: `vault_json_round_trips_and_refuses_damage`
(`src-tauri/src/project_notes/tests.rs:87-133`).

## Keychain

- Service `hangar-notes` (same for release and debug, PN:51-53), account `notes/<vault hex>`
  (PN:764-766). The same service holds team caches `team/<team key>`; Hangar Note never touches
  them ([[0002-hangar-notes-takeover]]).
- Value (`KeyRing::to_keychain` CN:340-352, `from_keychain` CN:355-373):
  `"v1" ( " " <key id 16 lc hex> ":" <key 64 lc hex> )+`, oldest first; solo holds one key
  (84 chars). `v<n>` with n != 1 is `NewerFormat`; upper case, double spaces, no key, duplicate ids
  are `Malformed`; both count as unusable and are **never overwritten**. A read error stops writes.
- Read on `open`/`status` while no ring is cached; then cached in memory. Written in `enable`
  (before the files) and `unlock`: union of stored ring, cache and new ring (`KeyRing::merge`, same
  id with other bytes is `Malformed`), at most 1280 UTF-16 units.
- Crates: `keyring = "4.2"` plus `keyring-core = "1"` (`src-tauri/Cargo.toml:58-62`). Windows:
  `keyring_core::Entry::new_with_modifiers(service, account, {"persistence": "Local"})` after
  `keyring::Entry::store_status()` set the default store (`src-tauri/src/secrets.rs:207-283`); this
  gives a Generic Credential with TargetName `notes/<hex>.hangar-notes`, UserName `notes/<hex>`,
  the password as UTF-16LE. macOS: Generic Password, service and account as above. Linux: Secret
  Service with the attributes `service` and `username`.

> [!question] Unverified
> macOS: reading an item Hangar created from a differently signed app probably raises an access
> prompt. Linux: whether the Secret Service store sets an extra `target` attribute without a
> modifier. Not measured.

## Note file and plaintext

```text
"hangar-note 1 " <key id 16 lc hex> "\n" <base64url-nopad( nonce24 || ciphertext || tag16 )> "\n"
file key = HKDF-SHA256(salt none, ikm = notes key,
                       info = field("hangar-notes/v1/file") || field(vault 16 B) || field(note id text))
aad      = field("hangar-notes/v1/note") || field([0x01]) || field(vault) || field(note id) || field(key id 8 B)
field(x) = u32_be(len(x)) || x
padded   = u32_be(len(pt)) || pt || zero bytes to a multiple of 256
AEAD     = XChaCha20-Poly1305, fresh random 24 byte nonce per write
```

- Reading tolerates CR before LF, needs exactly two lines ending in `\n`; format above 1 is
  `NewerFormat`; unknown key id `UnknownKey`; failed decryption `Decrypt`; padding must be zero and
  canonical; base64url decoded canonically.
- Limits: plaintext at most 1 MiB + 64 KiB, file at most 2 MiB (also the read cap; regular files
  only, no links), Markdown at most 1 MiB, else `TooLarge`.
- Plaintext (PN:378-410): compact `serde_json` of
  `NoteMeta { v: u64, title: String, created: u64, updated: u64, by: String }`, then `\n`, then the
  Markdown (may be empty). Times in Unix ms. Split at the first `\n`. Unknown meta fields are
  tolerated on read and dropped on rewrite; a missing field is `Unreadable`; `v` above 1
  `NewerFormat`, `v == 0` `Unreadable`.
- `by` in solo mode is `""` on create; saving keeps the existing meta, including `by`.
- Titles: invisible characters removed, trimmed, not empty, at most 200 chars, no control
  characters, no U+2028/2029 (Hangar `notes.rs:472-485`). An invalid stored title shows as
  "untitled".
- Writes always use the newest key of the ring (solo has one).

## Flows

- **Turn on, two steps:** `prepare` (PN:1550-1569) refuses with `AlreadyOn` if `vault.json` exists,
  generates vault id (16 random bytes), key ring (8 byte id then 32 byte key) and notes recovery
  code (16 bytes) in memory, valid 15 minutes; a second call returns the same code. The code shows
  as 8 groups of 4, starting with `N`. Copy clears the clipboard after 60 s if it still holds the
  code; "Save as file" writes `hangar-notes-recovery-code.txt` with `"{heading}\n\n{code}\n"` and
  refuses a target inside any Git repository (PN:819-848). "Turn on" is enabled only after the box
  "I have saved the code". Closing cancels and drops the code. `enable` (PN:1599-1666): re-read
  `vault.json`, `seal_code_slot`, write the keychain **before** the files, create the folder and
  check it, write `.gitattributes` and `README.md` if missing, `vault.json` with `create_new`.
  Nothing is staged or committed.
- **Code slot:** `base64url-nopad(0x01 || nonce24 || XChaCha20-Poly1305(key, nonce, ring_bin, aad))`,
  `key = HKDF-SHA256(none, code entropy 16 B, field("hangar-notes/v1/code-slot") || field(vault))`,
  `aad = field("hangar-notes/v1/code-slot") || field([0x01]) || field(vault)`,
  `ring_bin = 0x01 || count u8 || count x (key id 8 B || key 32 B)`.
- **Recovery code:** `0xA8 || entropy16 || SHA-256(field("hangar-notes/v1/recovery-code") ||
  field([0xA8]) || field(entropy16))[0..3]`, Crockford base32 of 20 bytes, 32 chars in groups of 4
  joined by `-`. Parsing ignores case, spaces and `-`, maps `O` to `0`, `I` and `L` to `1`. A team
  code has version `0x01`.
- **Unlock:** version 1 gives `teamCode`, a checksum error `typo`, any other parse error or a slot
  that does not open `wrongCode` (not errors, outcomes); no vault `NotOn`, team vault `TeamVault`.
  Then the keychain is written; if that fails, the ring still counts for this run.
- **List:** scan of all note files sorted by id, at most 5000 files and 256 MiB per scan, header
  checked first (128 bytes); cache per file by (mtime, length, key ids); sorted by `updated`
  descending, then title.
- **Create:** new UUID v4, `created = updated = now`, `by = ""`, empty body.
- **Save and rename:** decrypt the current file; unchanged body (or title) writes nothing; else
  `updated = max(now, old)` and seal the whole file anew.
- **Delete:** the sealed file is copied into the app's local data
  (`notes/shared/<vault hex>/.trash/<millis>-<id>.note`), then removed from the repository. Restore
  puts back the exact bytes if the id is free, else a new id with a new seal.
- **Move private and shared:** create at the target with title and body (shared gets new times),
  then delete the source (shared into the trash, private only if unchanged).
- **Locks:** only in process (`state` and `resolving` mutexes, PN:733-746). **No lock file**; two
  processes writing the same note lose one version silently. This is the state at `eedbfa40`;
  contract "shared-vault 1" (Hangar's ADR 0036, [[0021-solo-vaults]]) adds a lock file both apps
  take.
- **Git conflicts** (`status`, PN:1063-1196): `git status --porcelain=v1 -z --untracked-files=all
  --ignore-submodules=all -- .hangar/notes`; unmerged `DD AU UD UA DU AA UU`; `vault.json` first.
  Stages read only as the code promises (`UU`/`AA` 2 and 3, `UD`/`AU` 2, `DU`/`UA` 3) with
  `git cat-file blob :<n>:<path>`, capped at 2 MiB. `DD`: `git rm --cached`. Notes: both sides must
  open; equal title and body keeps ours; else the side with the larger `updated` keeps the id (tie:
  ours), the other becomes a new note titled `"<title> (<label>)"` (solo) cut to 200 chars, label
  from the UI (`sharedNotes.otherVersion`, at most 40 chars, no `(),` or control characters); the
  kept side is written with its exact bytes; then `git add`, never a commit. `vault.json`: only if
  both sides are format 1 and both rings are known locally; the smaller vault id wins and the
  loser's notes are sealed anew into the winner under the same id.
- **Solo has no key renewal and no new code.** The only mode change is solo to team (vault id
  kept, `codeSlot` dropped, the solo keychain entry stays). Never write a vault whose mode is team.
- **Status for the UI** (PN:207-237): `uncommitted`, `ignored`, `unreadable`, `resolved`.

## Known answers

`CN:846-853`, independently checked by `crates/hangar-team-crypto/test_vectors.py:618-646`.
Inputs: vault = bytes 0x20..0x2f; ring from entropy 0x30..0x57 (key id `3031323334353637`, key
0x38..0x57); note id `00112233-4455-4677-8899-aabbccddeeff`; nonce 0x70..0x87; code entropy
0x90..0x9f; slot nonce 0xb0..0xc7.

```text
VECTOR_NOTES_CODE      = N289-34MK-JJAS-D5WR-K6D9-Q74X-KTFN-7EZ3
VECTOR_NOTES_CODE_SLOT = AbCxsrO0tba3uLm6u7y9vr_AwcLDxMXGx0bpvJbLSUbivz_MPfpNIhFcAkRjuIMog6Olf1RwlQYplwUqSscF-caFaoqSBGNShGUcti_GHvxSPFc
VECTOR_NOTES_KEYCHAIN  = v1 3031323334353637:38393a3b3c3d3e3f404142434445464748494a4b4c4d4e4f5051525354555657
VECTOR_RECOVERY_CODE   = 0481-24GK-2GAH-C5RR-34D1-P70X-3RFW-2KAP   (team code, for the teamCode case)
```

`VECTOR_NOTE_FILE` and `VECTOR_NOTE_PLAINTEXT` are in CN:846-853; the vendored crate's own tests
check them. Hangar's app tests worth mirroring: `src-tauri/src/project_notes/tests.rs` (vault.json,
plaintext, conflicts, labels, git parsing, stage mapping, rebase, deleted on one side, two branches
that turned notes on, foreign vault, newer vault, unusable keychain entry).

## Open points

- The cross process lock is agreed as "shared-vault 1" (Hangar's ADR 0036, accepted 2026-11-30);
  Hangar Note takes it ([[0021-solo-vaults]]), Hangar builds its side.
- Hangar routes shared notes to itself, not to Hangar Note (`src-tauri/src/hangar_note.rs:343-347`,
  "phase 3").
- `.gitattributes` behavior on macOS and Linux is not measured (Hangar ADR 0006).
