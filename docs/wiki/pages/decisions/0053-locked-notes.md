---
title: "ADR 0053: Locked private notes"
type: decision
status: accepted
superseded_by:
tags: [notes, encryption, windows-hello, recovery, storage, sync, security]
sources: []
created: 2026-12-24
updated: 2026-12-24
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
| a stolen or sold disk, a copied folder, a backup medium | a program that asks for Hello under our name and gets the person to confirm |
| a sync service, a Git remote or an admin of a file server reading or changing the text | an administrator of the PC, a memory dump, the page file or hibernation file on an unencrypted disk |
| other programs reading the notes folder, also Hangar and an AI program | earlier plaintext copies outside our reach (see "What we say") |
| a changed or exchanged file: it does not open | deleting files, or putting an older sealed state of the same note back |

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
  vaults are shown as one list; new notes go to the one this PC made or opened first.
- The sealed metadata line carries title, times, original scope and path, and color. It has its own
  type: `NoteMeta` tolerates unknown fields but drops them on a rewrite. The ID stays the same.
- **The title is secret too**, because a title without one of its own is the first line. While
  locked, the app shows a single row, "Locked notes (3)". One unlock opens all of them.
- Version of a file is the SHA-256 of its sealed bytes; every write names the version it read. A
  mismatch is kept as a second sealed note, never as plaintext.
- A file that does not open is shown as damaged and left alone. A newer format is read only.

### Keys
- One random `KeyRing` per vault. In memory only while unlocked (`Zeroizing`), never in the OS
  keychain, a file, a log or the WebView.
- **Recovery code**, the existing one ([[0021-solo-vaults]]): 128 random bits, 8 groups of 4 characters. Required: the
  first note is locked only after the code was saved or printed and two of its groups typed back.
  It is the only slot in the shared folder, so there is nothing weak to guess offline. A copy of
  the slot lies in Hangar Note's data folder, in case `vault.json` gets lost.
- **Hello slot**, per PC, in Hangar Note's data folder (`lock-slots.json`), never in the shared
  folder: random challenge of 32 bytes; the Hello key signs it; HKDF-SHA256 over the signature with
  the challenge as salt and the vault ID in `info` gives 128 bits, which open the ring through the
  existing slot format. Fed to the unchanged crate through its public `Entropy` trait; a function
  for this in the shared crate would be cleaner and can follow.
- At set-up the public key verifies the signature as RSASSA-PKCS1-v1_5, and the slot is opened once
  before it counts. If that fails, there is no Hello slot. Never `ReplaceExisting` while a slot
  still depends on the key.
- **Without Hello:** the code opens the notes; the app says that a Windows PIN is enough for Hello,
  no camera or fingerprint reader needed. A device password is a later slot of its own (needed for
  Linux): Argon2id, RFC 9106 second choice (t=3, m=64 MiB, p=4, salt 128 bit, tag 256 bit; S7),
  parameters stored with the slot, upper limits when reading, in the data folder only.
- **PIN reset, new PC, new Windows account:** the Hello key is gone ("NotFound", S3; a reset
  deletes the keys by default, S4). The app says so, asks for the code once and makes a new slot.
- **A new code** can be made any time while unlocked; the key ring gets a new key and notes are
  sealed with it on their next save. An old copy of the folder still opens with the old code.
- **Hello key gone and code lost means the notes are lost.** No back door, no copy at the vendor.

### Locking a note
1. All views save; the note is read with its version.
2. It is sealed, written as a new file, synced, read back, opened and compared.
3. A journal entry (scope, ID, version; no text) is written.
4. Under the scope's lock and only at the unchanged version, the `.md` file and its index entry are
   removed for good, not into the trash.
5. Earlier versions (`history.forget`), a trash copy, reminder keys, set entries, marks, categories
   and the entry in `meta.json` go. Reminder keys are unsalted hashes of a task's words
   (`reminders.rs:93-125`), so they confirm a guess and must not wait for their 30 days.
6. The journal entry goes.

After a crash the next start finishes only if the plaintext still has the recorded version;
otherwise both stay and the app says so. "Remove lock" runs the same way back, into the original
scope or General. A note with images cannot be locked in the first version (the image files are
plaintext and may belong to other notes); the app names the reason.

### Lock state
`Locked`, `Unlocking`, `Unlocked`, `Locking`; one state for the app, held in Rust.
- Opens only by an action of the person, never at the start of the app.
- Locks after 5 minutes without input in a locked note, on Windows lock, user switch or remote
  disconnect (`WM_WTSSESSION_CHANGE`, S8), standby, quitting, and by "Lock now". The minutes are a
  setting (1, 5, 15); there is no "never".
- `Locking`: text is covered at once, views hand over what is not saved (the present flush, with a
  short limit), then the views drop the text and the key goes. If saving fails, the text is
  sealed into a rescue file in the data folder. Only if that fails too does the key stay, with the
  text covered and a message. Typed text is never dropped silently.
- A sticky note stays on the desktop as a cover with a lock and "Unlock", without title and with a
  neutral window title. Places are kept in a file of their own, since older versions take an unknown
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
| Images, image text cache | no images in the first version, so none in `image-text.json` |
| Hangar, "Send to Hangar", AI chat, local channel, command line | never; the backend refuses, not only the menu. Safe by construction: they read the plaintext store, which no longer has the note |
| Dictation | only while unlocked and without extra files; locking ends it |
| Export, print, move to a team | only after "Remove lock" |
| Copy | through the backend, kept out of clipboard history and cloud (S9), cleared after 60 seconds if still ours; other programs can read it meanwhile |
| Git | only sealed bytes from now on; the older history keeps the plaintext |
| Hangar Drive | not carried until Drive has a new profile number for `locked/` |
| Temp files, logs, crash reports | writes carry only sealed bytes; errors name neither title nor text |
| WebView | text only while unlocked, nothing in local storage; spell check off, because we could not confirm that it stays on the PC in WebView2 [UNVERIFIED]. Memory of the web process cannot be wiped, only the view destroyed |
| Screenshots, Recall | `SetWindowDisplayAffinity` with `WDA_MONITOR`, Microsoft's way for Recall (S10); "no guarantee" by its own documentation (S11) |

### What we say at the first locking
> From now on this note is encrypted. Earlier copies may still exist: in backups, in the Git history,
> in Hangar Drive (30 days by default) and on your other computers, in Windows' shadow copies and
> as remains on the disk. We cannot delete those. If the note was very secret, change what it
> contains (passwords) and turn on Windows' drive encryption.
>
> It disappears from Hangar, and from your other computers too if you use Hangar Drive.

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
- The locked notes need a store, a list and a trash of their own.

### Checks before building
- > [!question] Unverified
  > Microsoft's pages contradict each other on the signature: the class page says RSA PSS (S2), the
  > guide RSASSA-PKCS1-v1_5 (S3). Only the latter gives the same signature, and so the same key,
  > every time. KeePassXC relies on it. Without that the Hello slot falls. To be tested on Windows
  > 10 1809, Windows 11 and a PC without TPM.
- > [!question] Unverified
  > Neither class is on Microsoft's list of APIs that desktop apps cannot use (S13), and KeePassXC
  > uses `KeyCredentialManager` from a desktop program. The variants with a window
  > (`RequestCreateForWindowAsync`, `RequestSignForWindowAsync`) are only documented from build
  > 26100 on; below that the prompt can open behind the app, KeePassXC brings it to the front itself.
- > [!question] Unverified
  > "An application can never use the keys from another application" (S3): whether this holds
  > between unpackaged desktop programs of the same user. We assume it does not. The prompt still
  > appears, but another program could open it.
- > [!question] Unverified
  > Whether a purely local account can use Hello keys: the guide asks for a Microsoft or Entra
  > account (S3), although a PIN also exists for local accounts.
- > [!question] Unverified
  > `WDA_MONITOR` with WebView2, transparent sticky notes and Windows 10.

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
