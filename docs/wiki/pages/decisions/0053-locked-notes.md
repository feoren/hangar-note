---
title: "ADR 0053: Locked private notes"
type: decision
status: accepted
superseded_by:
tags: [notes, encryption, windows-hello, recovery, storage, sync, security]
sources: []
created: 2026-12-24
updated: 2026-12-25
---

# ADR 0053: Locked private notes

## Context
The owner wants to lock single private notes: encrypted on disk, opened with Windows Hello. Private
notes are plain Markdown files in Hangar's notes folder, which Hangar, Hangar Note, Hangar Drive and
any backup read and write ([[0005-shared-notes-folder]]). Released versions of all of them stay in
use, so a locked note must survive them unchanged.

What the present code does with files it does not know:
- Hangar takes a folder for a scope only if it is named `general` or 32 hex digits
  (`src-tauri/src/notes.rs:454`, `:462-490`), and inside a scope adopts only plain `*.md` files
  (`:552`, `:993-1055`). Hangar Note has the same rules (`crates/hangar-note-core/src/notes.rs:522`,
  `:636`, `:1214`).
- Hangar Drive uploads and accepts only what its positive list names; everything else is excluded
  (`crates/hangar-drive-protocol/src/profile.rs`, `hangar_note_verdict`), and "the rules of a
  number never change; a changed rule set is a new number".
- An index entry whose file is gone is dropped; a save with an expected version for a missing note
  writes nothing (Hangar `src-tauri/src/notes.rs:993-1055`, `:1728-1777`).

What already exists for encryption: the sealed notes of a project folder (`vendor/hangar-team-crypto`,
`src/notes.rs`: `seal_note` 541, `open_note` 577, recovery code 634, code slot 666 and 694), the solo
format of `vault.json` (`crates/hangar-note-core/src/vault/format.rs:68`), sealed versions
(`history.rs:82`) and a sealed trash (`vault/store.rs`, `delete`).

## Threat model
| Protects against | Does not protect against |
| --- | --- |
| someone at the unlocked PC, while the notes are locked | a program running as the same user while they are unlocked: it can read memory, the keyboard and the screen |
| a copied folder, a backup medium; a stolen or sold disk only with a TPM or without a Hello slot | a stolen, unencrypted disk of a PC without a TPM: Hello then protects its key by software only, and the PIN can be guessed offline (S14) |
| a sync service, a Git remote or an admin of a file server reading or changing the text | an administrator of the PC, a memory dump, the page file or hibernation file on an unencrypted disk |
| other programs reading the notes folder, also Hangar and an AI program | a program of the same user that gets the person to confirm one Hello prompt: it then has **lasting access to all locked notes**, later ones included |
| a changed file: it does not open | earlier plaintext copies outside our reach (see "What we say") |
| an older state put back: noticed on computers that know the newer one | deleting files; an older state on a computer that never saw the newer one |

The number of locked notes, their IDs, times and sizes (in steps of 256 bytes) stay visible.

## Options

### Where the locked note lies
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Sealed text as `.md` in its scope | Hangar Drive takes it today | Hangar shows it as text, one keystroke destroys it; title stays in the index and file name; every reader (search, reminders, chat, send) needs its own exception, and one forgotten exception leaks or overwrites |
| New file type inside the scope (`.locked`) | near its note | Hangar ignores it, but the scope's index, trash and folder clean-up then share a folder with files they do not know |
| New fields in `folder.json` | one list | older Hangar versions set an index with unknown fields aside; title leaks |
| Only in Hangar Note's data folder | nothing shared changes | can never sync, is missed by whoever backs up the notes folder |
| Own folder beside the scopes, own store (chosen) | no change to Hangar; every existing reader misses it by construction | no sync through Hangar Drive before Drive knows the folder; own list and trash |
| Encrypt all notes | nothing to choose | ends the shared folder with Hangar and plain Markdown files |

### What opens it
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| `UserConsentVerifier` before showing the text | simple, official way for desktop windows (S1) | only answers "Verified"; it releases no key, so the key would lie readable beside it or in the keychain |
| Key in the OS keychain, as for solo vaults | exists | opens without any question for every program of this user |
| Hello key (`KeyCredentialManager`), signature turned into a key (chosen for Windows) | from Windows 10 on, key not exportable (S2), same way as KeePassXC (S5) | see "Checks before building"; key is lost with a PIN reset |
| WebAuthn PRF with Hello | made for deriving secrets | API there (S6), but Hello itself supports it, according to third parties only, since updates of 2026 for Windows 11 24H2 and 25H2 [UNVERIFIED]; not on our lowest version |
| Password only | everywhere | typed often, chosen weak, guessable offline wherever the file goes |

## Decision

### The owner's decisions (2026-12-24)
- **No back door:** if the Hello key is gone and the recovery code is lost, the locked notes are
  lost. That is why the code is required.
- **Locking deletes the plaintext copies in Hangar Note at once and for good** (the file, a trash
  copy, earlier versions), but only after the sealed file was read back and compared.

### Storage
- A locked note leaves its scope. New folder in the notes root:
  `locked/<vault id, 32 hex>/` with `vault.json` (solo format, code slot), `<note uuid>.note`
  (sealed with the vendored `seal_note`, unchanged), `.trash/` (sealed too) and its own `.lock`
  (`fsio::take_lock`). `locked` is no scope name for any released version, so **Hangar needs no
  change**: it neither lists nor touches the notes.
- The vault ID in the path keeps two PCs that both start one from overwriting each other. Several
  vaults are shown as one list.
- **The home vault is remembered, not guessed.** `locked-vaults.json` in the data folder holds the
  vault new notes go to and, per vault opened here, its code slot and a fingerprint of every key (a
  key's ID is public and could be copied). Only solo mode, only
  with a folder name equal to the vault ID, never a vault known as a project's or team's. A vault
  opened by its code is read only until the person says "put new notes here"; one never opened is
  not counted. A missing home vault is reported, never replaced unless the person
  starts over (step 6).
- The sealed metadata line carries `v`, `kind`, `rev`, `state`, title, times, original scope and
  path, and color, in a type of its own that keeps unknown fields (up to 48 KiB):
  - `kind: "locked"` is required. The shared crate stays unchanged, so a project's vault has the
    same labels and the same kind of code; a file without it "does not belong here".
  - `rev` grows with every write. `locked-seen.json` in the data folder remembers the highest one
    and its hash per note. An older state is shown as one, two texts with one number as a conflict;
    neither is overwritten. The person can take the file as it is.
  - `state` is `live` or `trash`; a file whose state does not fit its folder is not taken silently.
  - The path only serves to compute the scope. It is never opened or looked at: a network path
    alone makes Windows sign in there.
- **A locked note gets a random ID.** That of a note found without an entry is a hash of its file
  name (`notes.rs`, `stable_id`) and, as a file name in the synced vault, would confirm a guessed
  title. The old ID lies in the sealed metadata (`source`, not on copies), and "Remove lock" gives it
  back if it is free. Nothing in the vault is ever replaced by locking.
- **The title is secret too**, because a title without one of its own is the first line. While
  locked, the app shows a single row, "Locked notes (3)". One unlock opens all of them.
- Earlier versions lie in the scope `locked-<vault>`, never `shared-`, so that nothing tidying up
  project notes takes them. Rotation and "Remove lock" delete them.
- `.gitattributes` keeps Git from changing line ends. Limits as for shared notes (5000 files,
  256 MiB per listing), and 64 vaults.
- Version of a file is the SHA-256 of its sealed bytes; every write names the version it read. A
  mismatch is kept as a second sealed note, never as plaintext.
- A file that does not open is shown as damaged and left alone. A newer format is read only.

### Keys
- One random `KeyRing` per vault. In memory only while unlocked (`Zeroizing`), never in the OS
  keychain, a file, a log or the WebView.
- **Recovery code**, the existing one ([[0021-solo-vaults]]): 128 random bits, 8 groups of 4 characters. Required: the
  first note is locked only after the code was copied, saved as a file or written down and two of its
  groups typed back. The first version does not print it.
  It is the only slot in the shared folder, so there is nothing weak to guess offline. The code
  counts only after `vault.json` was read from disk and opened with it. The file with the code may
  not lie in the notes folder, the data folder, a Git work tree or a synced folder.
- **`vault.json` is compared with the copy** in the data folder before every write. If it differs
  (an older one from a sync, a foreign one, another computer's new code), nothing is overwritten
  and nothing new is locked until the code opens the one that is there. If it is missing, it is
  written from the copy only when the person asks for it. The writing key always comes from the
  confirmed slot; foreign rings are never merged (`KeyRing::merge` makes the last key the writing
  one).
- **The right code always opens.** If `vault.json` is damaged, exchanged or gone, the code is tried on
  the copy: the notes can be read, and the app says that the file was changed. Writing waits until
  the person has the own file put back; the other one is set aside beside it, a newer format is
  never replaced. A code that opens a ring without the known keys is somebody else's and changes
  nothing.
- **Hello slot**, per PC, in the data folder (`lock-slots.json`, readable by its owner only), never
  in the shared folder and not at all if the data folder is synced:
  - The key signs `"hangar-note/locked/v1/hello-sign" || 0x00 || vault || slot ID || 32 random bytes`.
  - The public key in the slot verifies the signature as RSASSA-PKCS1-v1_5 with SHA-256 **at set-up
    and at every unlock**; only that kind has exactly one signature per message. If it fails, the
    code opens the notes. Never a fallback to PSS.
  - HKDF-SHA256 with the random bytes as salt, the signature as key and
    `"hangar-note/locked/v1/hello-key" || 0x00 || vault || slot ID || SHA-256(public key)` as info gives 128
    bits. An exchanged slot, vault or PC therefore does not open. Fixed test vectors.
  - For now the 128 bits go through the existing slot format: a private adapter hands them to the
    shared crate's code type, exactly 16 bytes and exactly once; the nonce always comes from the
    operating system. This inner code is never shown, logged or accepted as a recovery code. A
    `seal_device_slot` in the shared crate, with a label of its own, follows later; Hello slots are
    local and can be made again.
  - Key names carry vault, build kind and slot ID. Made with `FailIfExists`, never
    `ReplaceExisting`.
  - Signature, derived bytes, HKDF's intermediate key and the ring are wiped after use. Windows' own
    buffers (`IBuffer`) and copies the hash functions leave on the stack cannot be wiped reliably.
  - A new slot is written as pending and replaces the old one only after it was opened once.
- **Hardware or not:** set-up asks `GetAttestationAsync`. Only `Success` counts as a hint of a TPM (no
  proof without checking the certificates); everything else means "not confirmed", not "no TPM".
  Then Hello is not preselected and needs a yes after this text: "This PC cannot show that it
  protects the key in hardware. Whoever has the disk can guess your PIN. Turn on drive encryption."
- **The prompt comes only after a click**, never at the start and never repeatedly. The help says:
  "Confirm Hello only if you have just chosen to unlock."
- **Without Hello:** the code opens the notes; the app says that a Windows PIN is enough for Hello,
  no camera or fingerprint reader needed. A device password is a later slot of its own (needed for
  Linux): Argon2id, RFC 9106 second choice (t=3, m=64 MiB, p=4, salt 128 bit, tag 256 bit; S7),
  parameters stored with the slot, upper limits when reading, in the data folder only.
- **PIN reset, new PC, new Windows account:** the Hello key is gone ("NotFound", S3; a reset
  deletes the keys by default, S4). The app says so, asks for the code once and makes a new slot.
- **"New code" is not in the first version.** Sealing the ring under a new code alone withdraws
  nothing: the old code opens the old ring, and with it every note not saved since. Later work, as a
  journaled procedure of its own:
  1. Add a key to the ring (`add_generated`).
  2. Save the new code, type two groups back.
  3. Write `vault.json` with old and new key under the new code and read it back.
  4. Seal every note and the trash again and check them; delete the old sealed versions; bring back
     rescued texts first.
  5. Only then cut the ring to the new key (`newest_keys(1)`), write `vault.json`, read it back, open
     it with the new code.
  6. Replace the copy, the Hello slot and the remembered slot; delete the old copy.

  A file that does not open, or that arrives with the old key, is reported and the old key kept.
  Other computers notice the changed slot already and are read only until the new code is typed.
  Old copies of the folder keep opening with the old code.
- **Hello key gone and code lost means the notes are lost.** No back door, no copy at the vendor.

### Locking a note
A journal in the data folder (readable by its owner only, since a file name can tell the title) is
written **before** the sealed file: scope, source ID, file name, title, index record, trash copies with their hashes, plaintext
version, vault, target ID, hash of the sealed file and the hidden name of step 4. So it usually tells
the title, until the last step; a move that stopped and is neither carried on nor given up keeps it
for good.

1. All views save; the note is read with its version. From here on the history refuses versions of
   this note, checked under its own lock, so that a save still running cannot add one afterwards
   (`NotesService::write`). The mark goes if locking is called off or the lock removed. It is an
   empty file `locked-away/<hash of scope and ID>`, so a second running program sees it at once.
2. `prepared`: the note is sealed and written as a new file.
3. `sealed`: it was read back from disk and is byte for byte the same.
4. Under the vault's lock `vault.json` is read again: still the confirmed slot, still its key.
   Otherwise the plaintext stays. Under the scope's lock the `.md` file is renamed to the hidden
   name (`.locking-<random>`), its hash is checked there, it is deleted, **then** the index changes.
   Until then the hidden file is plaintext, and a sync of the folder may upload it. If the hash differs,
   it goes back (`rename_no_replace`) and both stay. The name does not match the pattern that sweeps
   remove. On Unix the target folder is synced first. The sealed file may also be a later state
   that this computer opened (`locked-seen.json`): the person can edit the note before all traces
   are gone. A new title meanwhile counts as a change.
5. `removed`: trash copies and their entries, temporary files with the text, desktop notifications,
   reminder keys (from the present text **and** the earlier versions, before those go), earlier
   versions, set entries, marks, categories, `meta.json`, its title among the link titles turned down and
   everything held in memory go. Reminder
   keys are unsalted hashes of a task's words (`reminders.rs:93-125`) and confirm a guess; the key a
   task had in the note it was split off from stays for up to 30 days.
   What goes by the ID (versions, reminder keys, set entries, marks, categories, `meta.json`) stays
   if another note in the list has that ID by now, and its versions are counted in the result.
6. `cleaned`: from here on the ID may be another note's, so only temporary files and what is held in
   memory are looked at again. The journal is deleted once every place has reported. Until then the
   app says "not finished yet". Every step can be repeated.
- If the note cannot be hidden yet or went to the desktop in between, it stays in the list and its
  versions are kept as before until the move goes on.

| At the start | Then |
| --- | --- |
| `prepared`, sealed file missing or wrong hash | delete nothing, drop the journal, say so |
| `prepared`, hash right | wait for the next unlock, open, compare, go on |
| `sealed`, `.md` unchanged | step 4 |
| `sealed`, `.md` changed or renamed | keep both, say so |
| `sealed`, sealed file missing | put a hidden file back, drop the journal, say so |
| `sealed`, `vault.json` or key changed | put a hidden file back, keep the journal, say so |
| `sealed`, `.md` gone, sealed file right | go on with step 5 |
| `removed`, sealed file missing or changed | delete nothing more, say so |
| `removed`, sealed file right | repeat step 5 |
| `cleaned` | step 6: temporary files and places only |

- What cannot be assigned for sure is named, not deleted: `folder.json.broken-*`,
  `trash.json.broken-*`, unclear trash copies, images that only earlier versions named (with their
  recognized text in `image-text.json`). `[[Title]]` in other notes stays plaintext; the app says
  how many.
- **A note on its way counts as present** when the list tidies up versions, marks and categories; with a
  journal that cannot be read nothing is tidied up at all. The journal also holds the note's index
  record until the plaintext is gone, so that a note put back has its title and place again.
- **The key ring is only lent to a move** (`RingAccess`), for sealing, opening and the key prints in
  memory, never over a disk access; the session is checked each time. Locked before the journal
  exists: an error, nothing happened. Locked later: the move waits for the next unlock.
- **Check and delete are one** on Windows: both go through one handle that shares only reading, so
  a program that can still write the file makes the move wait. Where a drive knows only the older
  way to delete (FAT, some network drives), a read-only file loses that attribute first, through the
  same handle, and gets it back if it stays. macOS and Linux have no such handle:
  what a program with the file open writes right between the two is lost there.
- **Hidden plaintext without a readable journal** (`.locking-*`) is reported with its scope and number
  and offered as a note; its name is lost. Never deleted by the app. After that the person can have
  the unreadable journal removed.
- A locked note cannot be deleted for good while its move is open: only its sealed file proves that
  the plaintext's traces may go. Giving up a move whose plaintext is gone says what stays.
- **Copies in the trash** go by file name and hash, written into the journal before anything is deleted;
  a note that gets the ID later is safe. A copy goes only if its text is the note's present one.
  Any other is counted, reported and stays, whatever its ID, also one with an earlier text of the note:
  the ID of a file found in the folder comes from its name and belongs to every note that had it, such
  notes share their earlier versions, and once both were renamed nothing shows that any more.
  **Earlier versions** are kept by ID and cannot be told
  apart: those of a deleted note with the same ID go too, and the dialog has to say so.
- A temporary file of a write to the note goes at once. One of an index may hold the title and may
  belong to another program: the move stays "not finished yet" until the sweep's ten minutes are over.
- The mark of a locked note stays in the data folder. If a plaintext file with it comes back
  (another PC, Hangar Drive, an open Hangar window), the app says so, also while the move is not
  finished yet, and never deletes it; no version
  of it is kept until the person keeps the note as a plain one. Limits: a file that comes back
  without its index entry gets the ID of its file name and is then not recognized; and the mark of
  such an ID confirms a guessed name to somebody who reads the data folder.
- Dictation, the chat and the answers kept for other programs hold text in memory only. The app
  forgets them, and the shown notifications, when asked (`Places`); the journal waits for that.
- **"Remove lock"** has its own direction: write the `.md` with a new name if the old one is taken,
  read it back, compare, only then delete the sealed file and its versions (the sealed earlier
  versions are gone then, and the dialog has to say so), with the same hidden
  name and check. Until the `.md` is compared, carrying on needs the key: the title and the color come
  from the sealed note, not from the journal. If the scope is gone, General.
- A note with images cannot be locked in the first version (the image files are plaintext and may
  belong to other notes); the app names the reason.

### Lock state
`Locked`, `Unlocking`, `Unlocked`, `Locking`; one state for the app, held in Rust.
- Opens only by an action of the person, never at the start of the app.
- Locks after 5 minutes without input in a locked note, on Windows lock, user switch or remote
  disconnect (`WM_WTSSESSION_CHANGE` with `WTS_SESSION_LOCK`, `WTS_CONSOLE_DISCONNECT`,
  `WTS_REMOTE_DISCONNECT`, S8), standby, quitting, and by "Lock now". The minutes are a
  setting (1, 5, 15); there is no "never".
- `Locking`: text is covered at once and the views hand over their last characters, for at most two
  seconds, before standby 250 ms, since Windows itself waits only about two; they pass on drafts all
  the time (every 500 ms at most). Then every text is **sealed in memory and the key goes, whatever
  the disk does**. The sealed bytes are written to the note, or
  to a rescue file in the data folder, and tried again until one works; quitting warns before that.
  The size limit applies while typing, so that sealing cannot fail for it.
- A view that does not answer in time is destroyed. Its last draft is kept, and the app says "The
  last characters may be missing." Without that message nothing is dropped.
- Every unlock has a session number and every lock raises it. A late Hello result, read or save
  with an old number is refused.
- The state's mutex is never held over a disk access: files are read before the key is used and
  written after it, long lists in batches, and the session is checked again each time.
- **Input** is what the person does: a draft or a save counts only if its text is another one than the
  view had. The page repeats a save the disk refuses, always with its text since the backend may not
  have taken it, and that must not keep the notes open.
- **A text belongs to the version it was typed into.** Every answer with a note's text has a number
  (`NoteView.opening`), and the page sends it with every draft, save, close and handover. A window that
  reads its note again may keep its editor, because somebody types or a lock comes first; it then keeps the
  old number too. The backend holds the earlier openings of a view until the page uses a newer number. A
  changed text under an old number makes that opening count again, so the save finds another file and
  makes a second note; an unchanged one writes nothing. A rename, `accept` or an earlier version that
  comes back moves a view on only if the text is still the same.
- A save answers `saved-as-copy` whenever the note behind the number is another one than its page was told,
  also if the text got there earlier (while the note was read again, or for another program). The page saves
  before it renames, recolors, deletes or moves the open note, so that it never means the other note.
- Reading a note again saves first and replaces the view only once the file was read. A text for an
  opening the backend does not know is refused with `no-view` and counts as "The last characters may be
  missing", except what still arrives for one the page closed itself. So does a text too large to hand over.
- **An empty new note** nobody wrote in goes for good when it is closed, through
  `locked_discard_blank` (notes area only): under the vault's lock, and only with revision 1, no text and
  the very bytes that were looked at. Written, renamed, open or on the desktop, it stays.
- The limit is checked in every backend command, not only by a timer, by the monotonic and the
  system clock; the earlier one wins. On wake-up too.
- If Windows cannot report session changes yet (`RPC_S_INVALID_BINDING`), the registration is tried
  again; until it works there is no unlocking.
- Views with text are destroyed or reloaded, also the notes area: an emptied text field keeps its
  undo history. No cache of titles outlives the lock.
- A sticky note whose window did not answer loses the window, not its place: it is in the list of the
  next start. At the end of Windows no page can answer, since the main thread waits then. What was typed
  in the last 500 ms may be missing, and "The last characters may be missing" is held in memory only,
  so after such an end nobody says it.
- Prompts are cancelled before and after the state changes: an unlock may begin in between.
- A sticky note stays on the desktop as a cover with a lock and "Unlock", without title and with a
  neutral window title. Places are kept in a file of their own (`locked-desk.json`), since older versions take an unknown
  scope in `meta.json` for a deleted note (`src-tauri/src/windows.rs:2163`).

### Every place text can reach
| Place | Locked note |
| --- | --- |
| List, preview, title, task bar, Alt+Tab | one row while locked; window title is always neutral |
| Search, search in notes | only in the notes area and only while unlocked, in memory |
| Quick search, backlinks, tasks page, project counts | never |
| Reminders | never; dialog says so if the note has due tasks |
| Trash, earlier versions | sealed, as for shared notes; plaintext ones are removed at locking |
| Desktop sets | removed from sets; not offered |
| Images, image text cache | the backend refuses pasted and dropped images; no images in the first version, so none in `image-text.json` |
| Hangar, "Send to Hangar", AI chat, local channel, command line | never; the backend refuses, not only the menu. Safe by construction: they read the plaintext store, which no longer has the note |
| Dictation | only while unlocked and without extra files; locking ends it |
| Export, print, move to a team | only after "Remove lock" |
| Copy | every way (keys, menu, dragging) through the backend, kept out of Windows' clipboard history and cloud (S9), cleared after 60 seconds, at locking and at quitting if still ours (by a mark in a clipboard format of our own, no copy of the text to compare); other programs, clipboard tools included, can read it meanwhile. After a crash, or when another program holds the clipboard at quitting, the text stays there: nothing of us runs any more that could clear it |
| Git | only sealed bytes from now on; the older history keeps the plaintext |
| Hangar Drive | not carried until Drive has a new profile number for `locked/` |
| Our own files and logs | only sealed bytes; errors name neither title nor text. Memory dumps, WebView2's crash data and the page file are outside that; WebView2 may send its crash data to Microsoft: `IsCustomCrashReportingEnabled` would stop that, but wry 0.57.4 builds the environment options itself and does not set it. Only an environment built by us (`with_environment`) could, and it would have to repeat wry's other options by hand; not done |
| Notifications of Windows | removed at locking |
| WebView | text only while unlocked, nothing in local storage; spell check off, because we could not confirm that it stays on the PC in WebView2 [UNVERIFIED]. Memory of the web process cannot be wiped, only the view destroyed |
| Screenshots, Recall | `SetWindowDisplayAffinity` with `WDA_MONITOR`, Microsoft's way for Recall (S10); "no guarantee" by its own documentation (S11) |

### What we say at the first locking
> From now on this note is encrypted. Earlier copies may still exist: in backups, in the Git history,
> in Hangar Drive (30 days by default), in the version history or trash of services like OneDrive or
> Dropbox, and on your other computers, in chats with an AI program, as a title in links
> of other notes, in earlier versions of a note it was split off from, in the trash after a merge
> (ADR 0075), in Windows' shadow copies and
> as remains on the disk. We cannot delete those. If the note was very secret, change what it
> contains (passwords) and turn on Windows' drive encryption.
>
> It disappears from Hangar, and from your other computers too if you use Hangar Drive.

- Before the first locking, at set-up: "Without Hello and without the code the notes are lost. We
  cannot open them either."
- We do not offer "secure erase": overwriting does not reliably reach all areas of flash memory
  (S12). An open Hangar window with unsaved text of the note can offer to save it as a new,
  plaintext note; the app asks the person to close it there first.

### Other computers
The folder can travel by Git or by copying; all of it is sealed. On another PC the code is entered
once, then that PC gets its own Hello slot. Hangar Drive carries it only after a new profile number;
until then **locking removes the note from the other PCs without bringing the sealed one there**.
The dialog says it before locking.

### macOS and Linux
The format knows nothing about Windows. A small interface, "available, set up, open, forget", with
one implementation per platform: Hello now, Keychain with access control later, device password for
Linux. The code works everywhere. Lock events of each platform feed the same state.

## Rejected
- `UserConsentVerifier` as the only barrier: a prompt, no encryption.
- Hiding the note without encryption: promises what it does not do.
- A password slot in the shared folder: guessable offline by everyone who gets a copy.
- Hello every time a note is opened: one unlock for all is simpler; the time limit covers the rest.
- A key copy at the vendor or a master key.

## Non-goals
- Shared (team) notes: they are encrypted already ([[0022-team-vaults]]); locking them per person
  needs its own decision.
- Images, reminders, search in quick search and AI chat for locked notes.
- Hiding that locked notes exist, or how many.

## Consequences
- Hangar and older Hangar Note versions show nothing of a locked note, not even a hint. A hint in
  Hangar would be a voluntary later change.
- Hangar Drive needs a new profile number that takes `locked/<32 hex>/vault.json`, `*.note` and the
  sealed trash, with a limit of 2 MiB per file.
- Contract notes-shared 1 stays; it gains the note that `locked/` in the root belongs to Hangar Note.
- A signature that leaks once cannot be called back by a new Hello slot, only by the rotation above.
- The locked notes need a store, a list and a trash of their own.

### Checks before building
- The kind of signature is settled by the documentation: the guide (S3, as of 2026-12-18) says the
  raw bytes are signed with RSASSA-PKCS1-v1_5 and SHA-256. The probe still measures it, on Windows
  10 1809, Windows 11 and a PC without TPM, together with the attestation status (without network
  and with a local account too) and a second program using the same key name.
- > [!question] Unverified
  > Neither class is on Microsoft's list of APIs that desktop apps cannot use (S13), and KeePassXC
  > uses `KeyCredentialManager` from a desktop program. The variants with a window
  > (`RequestCreateForWindowAsync`, `RequestSignForWindowAsync`) are only documented from build
  > 26100 on, and `windows` 0.62.2 has no bindings for them. So the prompt can open behind the app.
  > KeePassXC brings it to the front itself; we only allow it to come there
  > (`AllowSetForegroundWindow`) and touch no window of another program. Whether that is enough is
  > a hand check.
- > [!question] Unverified
  > "An application can never use the keys from another application" (S3): whether this holds
  > between unpackaged desktop programs of the same user. We assume it does not. The prompt still
  > appears, but another program could open it.
- > [!question] Unverified
  > Whether a purely local account can use Hello keys: the guide asks for a Microsoft or Entra
  > account (S3), although a PIN also exists for local accounts.
- > [!question] Unverified
  > Whether standby is always reported with Modern Standby; the order of writes on Windows after a
  > power cut; where WebView2 leaves its dumps and for how long.
- > [!question] Unverified
  > `WDA_MONITOR` with WebView2, transparent sticky notes and Windows 10.

### Built: Windows parts (step 5)
- `hello.rs`: a prompt only out of `Prompts::after_click`, one at a time, never on the main thread.
  "Cancel" gives the answer at once, also if Windows ignores it; a key or signature that comes later
  is deleted or wiped. As long as Windows still shows a cancelled prompt, no other action may ask
  (ten seconds at most), so two never stand next to each other. The signature check uses Windows' own RSA code. Tested with OpenSSL's and
  Windows' own signatures of both kinds; keys below 2048 bits do not count.
- `session_lock.rs`: a hidden top-level window on a thread of its own. The registration is tried again
  after 1, 2, 4 ... 30 seconds; `may_unlock` is false until it works and after the watch breaks off,
  which also locks.
- `locked_windows.rs`: the cover hides the web view first, then tells the page, and shows the view
  when the page reports its cover. It has a mutex of its own and never takes the lock state's.
  Unlocking lifts the cover while the state's mutex is held, and whoever locks covers a second time
  once the state is locked, so a lock and an unlock at the same moment always end covered.
- `secret_clipboard.rs`: text, exclusions and mark are written in one turn. **Measured on Windows 11
  (build 26300, 2026-12-24), on a window station of its own:** the sequence number moved on by one
  with each format (2 to 5) and by three more at closing (8), for the text formats Windows adds. The
  number of our own copy is therefore only known after closing, when another program may have
  copied something. The mark has no such gap.

### Built: connected (step 6)
- `locked/session.rs` (core) keeps every rule about when something may happen; `src-tauri/src/locked.rs`
  holds thin commands and what the core needs from the app (`Shell`, `Places`). `views.rs` names every
  state as a type of its own, errors only as codes.
- **One vault is open at a time**, not several: one key in memory, one row of notes to cover.
- **Windows:** the notes area alone gets the code, the set-up, Hello, lists and moves
  (`capabilities/locked-notes.json`). A sticky note `locked-note-<n>` reads and saves only the note the
  backend knows it by (`locked-note.json`); the number says nothing, and its file in the data folder,
  `locked-desk.json`, holds IDs and places only.
- `copy_text` and the chat refuse a window that shows locked notes. The local channel, the chat, the quick
  search and "Send to Hangar" read the plain notes' service, which knows no locked one (tested).
- **Start:** moves under way go on before the first list, the clean-up of versions and every window.
  After each unlock: rescued texts, moves, then the list.
- **End of Windows:** the notes lock at `WM_ENDSESSION`, not already at `WM_QUERYENDSESSION`: another
  program may call the shutdown off, and Windows waits for the answer to both.
- **Quit:** locks and waits. A text that no disk takes keeps the app open once; a second "Quit" within
  ten seconds ends it. An update never does.
- **`flush` of the local channel** also saves the open locked notes and answers "saved" only if none of
  their texts waits; that is no input. The pages are not asked: up to 500 ms of typing may still come.
- The recovery code goes to the notes area once, in the answer to `locked_begin_set_up`, and into the
  file the person chose; never into an event, an error or a log. A set-up ends with a lock and with
  the page that showed the code.
- **Starting over**, for whoever has lost both the code and Hello: `locked_begin_set_up` with
  `startOver`, only after a question. The old folder is not touched. Until the two groups are typed back
  the old place stays the home: a cancel, a lock or a crash changes nothing but, at worst, leaves an
  empty new folder. The last step is one write of `locked-vaults.json` that names the new home and makes
  the old vault read only; it is refused with `exists` if the home is no longer the one the person was
  asked about. With its code, or Hello after all, the old place can still be read, and only "put new
  notes here" lets it be written to again. Moves of the old place stay recorded and go on then; those
  that need no key and no write there end by themselves. A move names its vault (`Moved.vault`): one that
  waits for the old place can be given up, also if that place is missing or read only, which leaves
  every copy as it is. "Remove lock" is then given up as long as the plain note is in the list and
  opens, edited or not; without it only if the sealed file has its own name. Until then the note cannot be locked into the new place (`waits-for-other-vault`).
  Rescued text of the old place is announced (`rescuedWaiting`) and comes back with "put new notes
  here". A list nobody can read or a missing folder can be started over as well. The empty folder of a
  set-up that was given up is not listed once there is a home. Without one it is: it may be another
  computer's place whose notes are still to come.
- **A set-up that went through counts**, also if a lock or the end of the watch turned its answer into an
  error: `SetUp.vault` names the new place, and once the state names it as the home the code is valid.
  Trying again succeeds then; it makes nothing anew.

### Built: look of the open area (2026-12-25)
The owner asked for locked notes that look like the others, with a sign that they are locked. The
unlocked area is therefore no page of its own any more: it stands beside the sidebar in the looks
Hangar and Paper with the columns, rows, cards, note head, editor and footer of the normal view, and
one at a time in a narrow window.

- **Sign:** a strip over the list with a lock, the area's name, "Lock now" and the area's menu, and
  a lock at every title, in words for screen readers. Where the list is hidden (narrow, Paper's
  sheet), the note itself says "Locked note" and has "Lock now".
- **Own components, shared styles:** the area takes the classes and small parts of the normal view,
  never its state. Titles, texts and the cursor's place stay in components under the lock's epoch,
  so locking still removes them all at once.
- **Left out, not greyed:** chat, send, export, pictures, categories, backlinks, preview, pins and
  the text under a row's title. Trash and earlier versions keep a page of their own.
- **Changing the look** saves and closes an open note on the way to Paper, from the switch, the app
  menu and the settings alike (`useLockedLook.ts`); if that fails, the look stays. The notes area
  learns for it only whether a locked note is open.
- **No title in a tooltip:** Windows draws tooltips in windows of their own, which the capture
  protection may not reach. A shortened title therefore has none.
- **Search and rename** have the attributes of the editor against suggestions and spell checks.

## Evidence
Read on 2026-12-24.
- S1: https://learn.microsoft.com/en-us/uwp/api/windows.security.credentials.ui.userconsentverifier
  (desktop apps use `IUserConsentVerifierInterop::RequestVerificationForWindowAsync` with an HWND)
- S2: https://learn.microsoft.com/en-us/uwp/api/windows.security.credentials.keycredentialmanager
- S3: https://learn.microsoft.com/en-us/windows/apps/develop/security/windows-hello
  ("There is no way for the app to access the created private keys directly"; without a TPM the key
  is protected by software; `NotFound`: "PIN reset has occurred somewhere else and key is lost")
- S4: https://learn.microsoft.com/en-us/windows/security/identity-protection/hello-for-business/pin-reset
  (destructive reset is the default; for Microsoft accounts the only kind)
- S5: https://github.com/keepassxreboot/keepassxc, `src/quickunlock/WindowsHello.cpp`
- S6: https://github.com/microsoft/webauthn, `webauthn.h` (`bEnablePrf`); support in Hello itself
  only from https://www.corbado.com/blog/passkeys-prf-webauthn, and contradicting user reports
- S7: https://www.rfc-editor.org/rfc/rfc9106.html, section 4
- S8: https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsregistersessionnotification
- S9: https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats
  (`ExcludeClipboardContentFromMonitorProcessing`)
- S10: https://learn.microsoft.com/en-us/windows/apps/develop/windows-integration/recall/
- S11: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity
- S12: https://csrc.nist.gov/files/pubs/shared/itlb/itlbul2015-02.pdf (NIST bulletin on SP 800-88
  Rev. 1; read only as a search excerpt)
- S13: https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/winrt-api-desktop-app-support
- S14: https://synacktiv.com/publications/whfb-and-entra-id-say-hello-to-your-new-cache-flow,
  https://github.com/Banaanhangwagen/WINHELLO2hashcat (guessing the PIN offline without a TPM; from
  the security review, not read again)
