---
title: Local channel and command line (contract, Hangar Note side)
type: synthesis
tags: [contract, ipc, cli, security]
sources: []
created: 2026-11-26
updated: 2026-12-25
---

# Local channel and command line

Decision: [[0002-hangar-notes-takeover]] ("Detection and start", "Local channel"). Code:
`crates/hangar-note-core/src/channel/` (`mod.rs` routes, server and client; `proof.rs` the server proof;
`slots.rs` connection slots; `http.rs` the HTTP subset), `crates/hangar-note-core/src/winsec.rs` (Windows DACL
and `SO_EXCLUSIVEADDRUSE`), `crates/hangar-note-core/src/cli.rs`, `crates/hangar-note-core/src/install.rs`. Contract version 1.

## Files in Hangar Note's local data folder (`com.feoren.hangar-note`)
- `install.json` `{ version: 1, contract: 1, exe, appVersion, notesRoot, commands }`, written atomically on
  every start, except when the program lies in a folder Hangar Drive syncs (a folder
  `.hangar-drive` in its folder or any folder above it, or a path that cannot be checked;
  [[0013-hangar-family]], amendment of 2026-11-29): then nothing is written and an older file
  stays as it is. A debug start writes its debug executable only when the checkout does not lie in
  such a folder; in a synced checkout a debug start writes no `install.json`, so Hangar finds the
  installed app's (or none) and never starts a debug build from there. `notesRoot` (`"hangar"` or
  `"development"`, see "Additions after 0.2.0") is for detection only; Hangar routes by the proven
  hello, never by this file. `commands` (see "Additions after 0.2.0", item 4) lists the command
  line forms this build takes beyond the first ones: `["new-folder", "open-shared"]`.
- `endpoint.json` `{ version: 1, port, pid, token, teamToken }`, written atomically on every
  start and removed on quit if it is still this run's. Owner only: 0600 on Unix; on Windows created
  through `CreateFileW` with the descriptor
  `D:P(A;;FA;;;SY)(A;;FA;;;<user SID>)S:(ML;;NWNRNX;;;ME)`: an explicit protected DACL, so no ACE
  is inherited from the folder, and a medium integrity label, so no process below medium integrity
  may read, write or execute it. `token` and `teamToken` are 64 lowercase hex digits each (32
  random bytes), new each start; a file without `teamToken`, or with the same value twice, is
  refused.
  A crash leaves the file behind; a client then finds nothing listening, or a program that took
  the port and cannot prove itself, and treats the app as not running.

## Command line
```text
hangar-note                                   the app
hangar-note open [--folder P] [--note ID]
hangar-note open --shared --folder P --note ID  a shared project note on its page
hangar-note quick [--folder P]
hangar-note capture [--folder P] [--source S]  text on stdin, at most 1 MiB UTF-8
hangar-note new [--folder P]                  a new, empty note (General: a sticky note)
hangar-note today                             the note of today in the notes area
```
`new` ([[0012-one-click-note]]) takes only `--folder`; anything else after it is a wrong command
line (exit 2). Without `--folder` it opens a new, empty sticky note in General in front with the cursor in it, the same
note the tray's "New note" makes. Started without a running app, the process becomes the app,
brings back the sticky notes that were on the desktop and shows no notes area; handed to a
running app, the notes area stays as it is. The Start menu shortcut "New note" and the jump
list task of that name start it. A `new` within 500 ms of the last one does nothing, and while
a new note nobody wrote in is open, `new` brings that one to the front instead of making another. It exits 0 once
handed over (the plugin forwards arguments only, there is no answer to wait for).
`new --folder P` (Hangar's notes panel, its ADR 0037) makes P "This project" and starts the
notes area's quick note there: the area comes to the front with an empty private note of that
project and the cursor in its text, made a note on disk once something is typed (as "New note"
in the notes area). It is the same request as `quick --folder P`; read only, the project shows
without a draft. P must be absolute and on this computer: a share (`\\server\share`,
`\\?\UNC\...`) or a device path (`\\.\...`) is exit 2.
`open --shared --folder P --note ID` ([[0021-solo-vaults]]) opens the shared project note ID
(a vault note's UUID, any case, lower cased) of the working folder P on its page in the notes
area. `--shared` without `--folder` or `--note`, an ID that is no UUID, a relative folder and a
share or device path are exit 2. P becomes "This project"; the notes area gets the request
`openShared` with P's scope key (`folderKey`) and the ID, never the path. Shared notes open: the
page opens. Locked: the project shows with the line "Enter code", and the note opens once the
person unlocks them there (unless they moved to another project meanwhile). Off, a team's,
damaged, a newer format or any other line: the project shows with that line, nothing opens. A
second start hands it over like every command; the running app does the same.
`today` ([[0015-pin-today-templates]]) takes no option either (anything after it: exit 2). It opens
the notes area with the note of today: the one recorded for the local day in General, else the
newest note in General titled exactly with today's date in the app's language, else a new draft
titled with that date, which becomes a note only once something is typed. The day and its title
are the window's (local time, the app's language), so a forwarded `today` and a cold start do the
same. A note of today that sits on the desktop comes to the front there. Started without a running
app, the process becomes the app and opens the notes area; handed to a running app, the notes area
comes to the front. The tray's "Note for today" and the jump list task of that name start the same.
It exits 0 once handed over. Additive: an older Hangar Note started with `today` exits 2
("Unknown command") as for any command it does not know, and a `today` handed to an older running
app is logged and ignored there.
`--folder` must be absolute and becomes "This project"; without it a capture lands in General.
`--source` names where the text came from in the capture's heading (rule under "`capture`"
below); a source that breaks the rule is a wrong command line (exit 2). On the local channel,
`/open` with `shared` still answers `"shared": "unavailable"` and shows the private notes with a
notice; only the command line opens a shared note. A second start hands its arguments to the running
app through the single-instance plugin; `capture` sends its text over the channel instead (argv on
Windows is limited to 32 767 characters).

`capture` exits 0 only once the running app answered `{ ok: true }` with a valid proof:

| Exit | Meaning |
|---|---|
| 0 | delivered and confirmed |
| 1 | failed: refused for another reason (`too-large`, `invalid`, ...) or the channel broke before the text went out |
| 2 | wrong command line (an invalid `--source` included), or more than 1 MiB or no UTF-8 on stdin |
| 3 | read only: the running app answered `read-only` (another Hangar Note holds the writer lock), or no app runs and no notes root resolves (the app is then not started); since [[0005-shared-notes-folder]] there is no handover to wait for |
| 4 | not delivered: the text went out but no proven answer came back, or an app runs whose channel did not answer (the capture guard) |

Without a running app (no endpoint, nobody listening, or no valid proof) the capturing process
becomes the app and keeps the text in memory. Should another Hangar Note hold the single instance
after all, the plugin would forward the arguments only and exit 0; a capture guard (a Tauri
resource dropped by the plugin's `cleanup_before_exit`) exits 4 first. Verified in the code of
tauri 2.12.7 and tauri-plugin-single-instance 2.5.5 for Windows and Linux.

> [!question] Unverified
> On macOS the single-instance plugin exits without `cleanup_before_exit`, so this rare case
> (an app running without a working channel) still ends with 0 there.

## HTTP
- `POST http://127.0.0.1:<port>/<route>`, `Host: 127.0.0.1:<port>`,
  `Content-Type: application/json`, `X-Channel-Nonce: <64 lowercase hex>`, `Content-Length`; for
  every route but the hello also `Authorization: Bearer <token>` and a JSON body with
  `version: 1`.
- **One exchange, one connection:** the hello goes out with `Connection: keep-alive`, the real
  request on the same connection with `Connection: close`. The server keeps the connection after a
  hello only if the client did not ask to close and a head slot for the request is free; it says
  so with `Connection: keep-alive` in the hello's answer. The request after a hello is the last;
  anything else (a request without a hello, a hello with `Connection: close`, HTTP/1.0 without
  keep-alive) closes after its answer. Every answer carries `Content-Length`.
- **Scopes:** every route under `/team/` takes `teamToken` only, every other route `token` only.
  Phase 1 has no team route, so a team path with `teamToken` gets `unknown-route` (404) and with
  `token` `unauthorized` (401). The proof key comes from `token` in both scopes.
- Checked in this order: any `Origin` or `Sec-Fetch-*` header or another `Host` (403
  `forbidden`), a `Content-Type` other than `application/json` with optional parameters (415
  `unsupported-media-type`), a missing or malformed nonce (400 `bad-request`), then the token of
  the route's scope in constant time (401 `unauthorized`).
- Body limits: 0 for the hello, 8 MiB for `capture` and `create` (1 MiB of text, JSON escaping
  included), 64 KiB for the rest, checked before the body is read.
- Connections: until its head is read, a connection holds one of 16 head slots and has 2 s for the
  whole head. With all taken, a new one closes the oldest silent connection (nothing of its head
  arrived) whose grace is over: 1 s for a new connection, 250 ms for one waiting for its request
  after a hello. Past 32 head threads with none silent, a new connection waits up to 2 s for one
  to end and is closed unanswered only then; without the wait, a flood of finished hellos kept a
  valid client out about once in 40 runs of the test, because head threads not yet scheduled
  still counted as busy. A connection gives its head slot back as soon as its head is read,
  before it is answered; only the request after a hello keeps the head thread of its connection
  and goes back into the open slots at once, so it never waits for a thread or loses it to a
  newer connection (security review N1, N2). An
  authenticated request then holds one of 16 slots (beyond: 503 `busy`) with 15 s for its body,
  and its answer waits up to 1 s for the client to finish. An answer without a valid token (a
  hello that closes, any refusal) waits at most 100 ms, and only while fewer than 32 others do;
  beyond, the socket closes at once. Taken from Hangar's gate (`gate_service.rs`), plus the second
  security review (N-C: finished hellos must not fill the slots).
- On Windows the socket is bound with `SO_EXCLUSIVEADDRUSE`, so no other socket can share the
  address while the app runs.
- Answers always carry `version: 1`; the hello's answer is exactly
  `{"version":1,"notesRoot":"hangar"}` or `{"version":1,"notesRoot":"development"}` (fields in
  this order), and a client ignores fields it does not know. Errors: `{ version: 1, error: <code> }` with the codes
  `bad-request`, `unsupported-version`, `unauthorized`, `forbidden`, `unknown-route`,
  `method-not-allowed`, `length-required`, `too-large`, `unsupported-media-type`,
  `headers-too-large`, `not-implemented`, `busy` (503), `read-only` (409), `unknown-note` (404),
  `invalid`, `internal`, and the storage codes `denied` (500), `disk-full` (500), `not-found`
  (404), `io` (500) and `too-large` (413, also for a note over 1 MiB in `create`). A storage code
  never carries the OS text or a path. Hangar Note's log names only the scope key, the kind of
  file and the OS error number (`fsio::storage_log`, finding B3 of the complete security review).

## Storage codes
The same five codes reach the window (`src/api.ts` `storageError`, one sentence each in
`i18n/<language>.json` under `storage.*`) and the channel. Mapped in `crates/hangar-note-core/src/fsio.rs`
(`StorageCode::of`), the OS error number first, then the portable `io::ErrorKind`:

| Code | Windows | Unix | Kind |
|---|---|---|---|
| `denied` | 5 access denied, 19 write protect, 32 sharing violation, 33 lock violation | `EACCES`, `EPERM`, `EROFS` | `PermissionDenied`, `ReadOnlyFilesystem` |
| `disk-full` | 39, 112 | `ENOSPC` | `StorageFull`, `QuotaExceeded` |
| `too-large` | | `EFBIG` | `FileTooLarge`; a note over 1 MiB |
| `not-found` | 2, 3 | `ENOENT` | `NotFound`; an unknown note (window only) |
| `io` | anything else | anything else | anything else |

## Server proof
1. The client reads `endpoint.json`, makes a fresh nonce (32 random bytes as 64 lowercase hex) and
   sends `POST /v1/hello` with `Content-Type`, the nonce, `Content-Length: 0`, and **no token and no
   body**. Sending the token here would let a program on a stale port learn it and prove itself to
   the next client.
2. The server answers 200 `{"version":1,"notesRoot":"hangar"}` (or `"development"`, see
   "Additions after 0.2.0"; before them the body was `{"version":1}`) with
   `X-Channel-Proof: hex(HMAC-SHA256(key, nonce || path || status || body))`:
   `key = SHA-256("hangar-channel-server" || token)`, `token` its 64 ASCII hex digits as written in
   `endpoint.json`, `nonce` the 64 ASCII hex digits as sent, `path` the request's path exactly as
   sent and routed on (ASCII, no query: `/v1/hello`, `/capture`, `/team/...`), `status` 3 ASCII
   digits, `body` the exact bytes after the blank line. The proof is 64 lowercase hex digits.
   Binding the path (security review L1b, contract 1 changed before it was frozen, agreed with
   Hangar) means an answer proven for one route never passes for another. The known answer
   below includes the path.
3. The client compares in constant time. Without status 200 and a valid proof it sends nothing
   else and treats the app as not running. A proven answer with `Connection: close` ends the
   exchange as `busy` (the app runs but takes no request now). Before the request, the client
   looks for 2 ms whether the server closed or reset the connection or sent anything more; then
   it sends nothing and treats the app as not running.
4. The real request carries a new nonce and the token of its scope, on the same connection; its
   answer (errors included) carries the proof over that nonce and that request's path. An answer
   without a valid proof counts as not delivered. On `open`, `quick` and `capture` a proven 200
   counts only with `"ok": true` in the body; anything else is refused as `invalid`
   (`channel::post_confirmed`, security review L1).

Known answer (computed with Python's `hashlib` and `hmac`, pinned in
`crates/hangar-note-core/src/channel/proof.rs`): token `0123456789abcdef` × 4, nonce `fedcba9876543210` × 4,
key `501e571e…4eabe0c`; path `/v1/hello`, status 200 and body `{"version":1}` give
`7c4469d30cb086970cbf2786c2d5f0803277d036a002776156c76cb97d3a3b8e`; path `/capture`, status 409
and body `{"version":1,"error":"read-only"}` give
`5d5c0f2ff0c3182cb072618dcc7be561d44b0c6cccf116cb84771dfd2d773f19`. With the same token and
nonce, path `/v1/hello` and status 200, the bodies `{"version":1,"notesRoot":"hangar"}` and
`{"version":1,"notesRoot":"development"}` give
`46a47ec175ed074a6101a1ab53ea63532ea03fee018f4cf9b35a15a0b1777212` and
`662b0b3161b3aa2d8f13b6c82009f5cb09b5ff091d5ed39fb44e519bd698dc6a` (also pinned in `proof.rs`;
the proof covers `notesRoot`, so a program on the port cannot claim another root).

## Routes

| Route | Body | Answer |
|---|---|---|
| `v1/hello` | none (token not sent) | `{ version: 1, notesRoot }` with the proof |
| `open` | `folder?`, `shared?`, `note?` | `{ ok: true }`, with `shared: "unavailable"` when asked for |
| `quick` | `folder?` | `{ ok: true }` |
| `capture` | `folder?`, `source?`, `text` | `{ ok: true, id }` once the note is on disk; `invalid` (400) for a `source` against the rule or a relative `folder`, `too-large` (413) for more than 1 MiB of text, `read-only` (409) while read only; on every error no file is written |
| `create` | `folder?`, `title`, `text?` | `{ id }` |
| `search` | `query` | `{ hits: [{ folderKey, path, id, title, excerpt, updatedAt, color, onDesktop, categories }] }`; `categories` (ids, [[0011-categories]]) added after 0.2.0, so a client ignores fields it does not know |
| `excerpts` | `folder?`, `limit?` | `{ notes: [{ id, title, excerpt, updatedAt }] }`, newest first, at most 200 |
| `flush` | none | `{ saved }`: every editor was asked to save, `true` once all answered saved |
| `team/...` | | none on Hangar Note's own channel; takes `teamToken` only. The team routes of phase 3 (`team/status`, `team/open`, `team/seal`) are served by Hangar (its ADR 0036), and Hangar Note is their client ([[0022-team-vaults]], section "Hangar Note's client of the team routes" below) |

Neither note text nor a token is ever logged; the request kinds log by name only. Both tokens,
the proof key and the endpoint file's bytes are held in `Zeroizing` and never shown by `Debug`.

### `capture` (complete security review, finding B1)
- The backend writes the note before it answers: `NotesService::capture` with the capture block
  that `appendCapture` (`src/noteText.ts`) used to build in the window, ported to
  `crates/hangar-note-core/src/capture.rs` with the same test cases. Heading
  `_<notes.capturedFrom>_` ("From {source}, {time}" and its eleven translations), `{source}` the
  request's `source`, else the last part of `folder`, else General by its name in the notes area
  (`notes.general`: "Private", German "Privat"), `{time}` as `captureStamp`
  (`Intl.DateTimeFormat` with `day: numeric, month: short, hour: 2-digit, minute: 2-digit`, the
  strings of Node 26.13.1 / ICU 78.3 pinned in the tests), then the text in a code fence it does
  not contain. The language is `language` in `settings.json`, English without one; the time is the computer's local time (`GetLocalTime` on
  Windows, `localtime_r` elsewhere). The title follows the first line (`titleFromText`), and the
  note stays auto titled as a quick note does; color: `newNoteColor`.
- `source` follows the rule of a title (`capture::validate_source`, which is
  `notes::validate_title`): invisible characters dropped (`naming::without_invisible`, emoji and
  joiner sequences kept), trimmed, then 1 to 200 characters with no control character and no
  U+2028 or U+2029. Checked before anything is written; JSON `null` counts as not given. In the
  heading it is escaped exactly like a folder name (`heading_text`: control characters and line
  breaks become spaces, white space runs one space, and `\`, `_`, `*`, `` ` ``, `~`, `[` and `]`
  get a backslash), and the title shows it as typed. HTML stays text in the preview
  (`html: false`); an address or e-mail address in it is linkified there but drawn as a
  highlighted span, never as a link that navigates (`src/markdownPreview.ts`).
- Without `folder` the note lands in General and the notes area keeps its "This project".
- Only then does the route answer `{ ok: true, id }`; the notes area gets
  `{ kind: "openNote", folder, id }`, never the text. A full request queue or a notes area that
  never loads loses nothing.
- Requests waiting for the notes area: beyond 32, the oldest without content (`showProject`,
  `quick`, `openNote`, `sharedUnavailable`) are dropped, a held `capture` never. That
  `{ kind: "capture", folder, text }` remains only for a capture that started the app itself and
  whose note could not be written there (still read only, a storage failure): the notes area then
  holds the text in a draft to copy, as before.
- Tests (`crates/hangar-note-core/src/lib.rs`, real `NotesStore` under `tests/.tmp/`): after `ok` the `.md` with
  the marker text is on disk without anyone taking the requests; 33 captures are 33 notes; read
  only answers 409 and leaves the folder empty.

### Memory of tokens (finding B5)
Every request and answer head is read through `channel::http::WipingReader`, whose buffer is
overwritten as it is consumed and when dropped (`std::io::BufReader` kept the head with the bearer
token until reused). Head lines, the client's request head and the JSON of the endpoint file and
of the client's body are built in buffers of their final size (`to_json_wiped` measures first),
so no growing buffer leaves a copy behind. Test: after `read_head` the buffer no longer holds the
marker token.

## Additions after 0.2.0
Additive fields in contract 1, the first three decided by the owner on 2026-11-29 for Hangar's phase 2; the
version stays 1 and clients ignore fields they do not know.
1. **`notesRoot`** in the hello's body (covered by the proof) and in `install.json` (detection
   only): `"development"` exactly when a development root is active, taken from the notes root
   the start actually resolved (`access::resolve_root`), never from `HANGAR_NOTE_NOTES_ROOT`
   itself, so a variable that names Hangar's own folder still gives `"hangar"`.
2. **`source`** optional on `capture` and `--source S` on the command line: replaces the folder
   name in the heading, by the rule above; invalid is `invalid` (400) or exit 2, nothing written.
3. **`folder`** optional on `capture` and `--folder` optional on the command line: without it the
   note lands in General, its heading naming `source` or General. Exit 3 when no notes root
   resolves and a capture without a running app becoming the app work as before.
4. **`commands`** in `install.json` (agreed with Hangar on 2026-11-30 for its notes panel, its
   ADR 0037): an array of names of command line forms this build takes, written only by builds
   that take them: `new-folder` for `new --folder P`, `open-shared` for
   `open --shared --folder P --note ID` (`install::COMMANDS`, a test parses each name's form).
   `version` stays 1. A reader ignores names it does not know; an absent, empty or malformed
   list means none of them, never an invalid `install.json`. Hangar starts either form only
   while its name is listed, so an older Hangar Note never gets a command it would refuse (a
   detached start shows Hangar no exit code); without `new-folder` it starts `quick [--folder P]`.

**Rule for Hangar:** route a capture or the daily review to Hangar Note only after a proven hello
whose body says `"notesRoot": "hangar"`. Without the field (a Hangar Note from before these
additions) or with `"development"` (a debug build on a test root), Hangar writes the note itself.
The field is also the only sign that `source` and a missing `folder` are understood: an older app
refuses both with `bad-request`, since its `capture` body takes no unknown field and needs
`folder`. `hangar-note capture` does not look at `notesRoot` itself, so Hangar's hello comes first
on that path too; its exit 0 is delivered, 1, 2 and 3 mean nothing was written, and 4 means the
note may be on disk. Should the app have quit since the hello, the command starts it and stays
running as the app, so Hangar must not wait for it to end.

## Hangar's side (phase 2)
Hangar's proposal of 2026-11-29 for its own server in contract 1, confirmed by Hangar Note with
the changes marked "changed". Hangar built its side on 2026-11-29 (Hangar's ADR 0035, not yet
released); Hangar Note built its client on 2026-11-30 ([[0020-send-to-hangar]],
`crates/hangar-note-core/src/to_hangar/`), not yet released and not yet run against Hangar.
Hangar Note is the client here; every rule of "HTTP" and "Server proof" applies with the roles
swapped, except where this section says otherwise.

**Files and detection**
- `endpoint.json` `{ version: 1, port, pid, token, teamToken }` in Hangar's local data folder
  (`com.feoren.hangar`), owner only with the same descriptor and label as Hangar Note's.
- `install.json` `{ version: 1, exe, appVersion }` there tells "installed" ([[0013-hangar-family]]);
  `endpoint.json` with a proven hello tells "running with a channel". Hangar Note never infers one
  from the other.
- Release builds only; a debug Hangar serves no channel without an opt-in of its own.

**Proof** (changed): the same construction as "Server proof", but with the label
`hangar-app-channel-server` in place of `hangar-channel-server`, so an answer of one app's server
can never pass as the other's, even with equal tokens. The hello's body is exactly
`{"version":1}`. Known answers are pinned in both repositories before either side ships.
Known answers (sent by Hangar, computed again independently with Python's `hashlib` and `hmac`,
pinned in `crates/hangar-note-core/src/channel/proof.rs` as `APP_KEY_LABEL`): token
`0123456789abcdef` × 4, nonce `fedcba9876543210` × 4, key
`e799e91182a183d8c1542de9dc05244a596fb002ba6b11d7c83cba31a2a78cae`; path `/v1/hello`, status 200,
body `{"version":1}` give `9ded56bfba2eda171cd71bc8e8c7fedb2f2bb40ab0431bed85a194352f5aa8b7`;
path `/send`, status 404, body `{"version":1,"error":"unknown-session"}` give
`1d72b98f7276083622c2f17febba0774536987b84ce24969a3d026a64016b53a`. Hangar Note's key
(`501e571e…`) proves neither.

**HTTP:** the same checks, order, codes, body limits (64 KiB for every route here) and slots;
`team/...` answers `unknown-route` (404) with `teamToken` and `unauthorized` (401) with `token`
until Hangar serves the team routes of its ADR 0036 (4 MiB for `team/open` and `team/seal`).

**Routes**

| Route | Body | Answer |
|---|---|---|
| `v1/hello` | none | `{"version":1}` with the proof |
| `sessions` | `{ version }` | `{ version, instance, sessions: [{ id, title, folder, program, kind, state, active }] }` |
| `send` | `{ version, instance, session, text, source? }` | `{ version, ok: true, id, waiting: true }` |
| `events` | `{ version, cursor, waitMs }` | `{ version, cursor, events: [...] }` or `{ version, reset: true }` |

- `sessions`: running sessions only, at most 200, never screen content. `instance` is 16
  lowercase hex digits, new for each run of Hangar. `kind` is `agent` or `shell`; `state` one of
  `working`, `waiting`, `idle`, `starting`; `active` a boolean. Hangar Note refuses the whole
  answer (as `invalid`) when it holds more than 200 sessions or a field outside these values.
  `folder` is an absolute path on a local drive (Hangar sends no share, device or WSL path);
  Hangar Note still checks it as it checks `--folder` before using it as a project folder.
  `title` and `program` are shown as plain text only.
- `send`: the text **always** becomes a waiting card in Hangar that the person pastes with one
  click; never Enter, never an automatic paste (any process of the same user can read
  `endpoint.json`, so a direct paste would bypass Hangar's rule of no input without a click).
  `text` holds at most 8000 characters after Hangar's cleaning; Hangar Note never cuts a longer
  note, it shows "too long" instead (changed: no silent shortening). `source` follows the title
  rule of `capture`. Errors: `unknown-session` (404, also for an `instance` of an earlier run),
  `ended` (409), `too-large` (413), `invalid` (400), `queue-full` (429: 5 per session, 20 in all),
  `busy` (503: more than 10 sends a minute).
- `events`: a long poll, not server-sent events (the proof covers the whole body, so the answer
  needs a `Content-Length`). `cursor` is `null` the first time, then the last answer's value;
  `waitMs` at most 25000. Kinds: `sessions-changed` without data, and (changed: added)
  `send-settled` with `id` and `outcome` `pasted` or `discarded`, so Hangar Note can clear its
  "waiting in Hangar". `reset: true` means: drop the cursor, read `sessions` again.
- Hangar Note polls `events` only while the notes area is shown or a send of its own waits, and
  after a failed poll waits at least 5 s before the next.

**As Hangar built it** (Hangar's message of 2026-11-29, agreed by Hangar Note; stricter than or
filling gaps in the text above):
- `id` (in `sessions` and in the answer of `send`) and `session` (in the body of `send`) are JSON
  numbers (non-negative integers; Hangar Note refuses one above 2^53 - 1 as `invalid`).
- `send` to a session of `kind: shell` answers `invalid` (400): a shell takes no text, as with
  messages between partners. Shells still appear in `sessions`; Hangar Note never offers one as a
  target.
- Refusals with `queue-full` count towards the rate of 10 sends a minute; other refusals do not.
- `events`: at most 4 polls at once, a fifth gets `busy` (503); the cursor reads
  `<instance>-<n>`, but Hangar Note treats it as opaque and sends it back unchanged; the log holds
  256 events, beyond that the answer is `reset: true`.
- An unknown field in a request body is `bad-request` (400), as on Hangar Note's own routes, so a
  new optional field needs a check of Hangar's version first.
- On macOS and Linux `sessions` filters `folder` by the shape of the path only; network and
  removable drives can appear, which Hangar Note's own check of the folder catches.
- A debug build of Hangar serves the channel only with `HANGAR_DEBUG_CHANNEL=1`.

**Hangar Note's client** ([[0020-send-to-hangar]]; tests against a server in the test that plays
Hangar's side, `to_hangar/tests.rs`):
- `endpoint.json` only read, with the checks of Hangar Note's own file (4 KiB, no link, version 1,
  two different 64 hex tokens) and port not 0; a debug build may read another folder named in
  `HANGAR_NOTE_HANGAR_DIR`.
- Every call one proven exchange with `APP_KEY_LABEL`: hello with a fresh nonce and no token, then
  `sessions`, `send` or `events` on the same connection with a new nonce and the token. No valid
  proof on the hello: "not reachable", nothing else sent; no valid proof on the answer: "not
  delivered".
- Answers refused whole (`invalid`) on any breach: `version` other than 1, an ID that is no
  integer from 0 to 2^53 - 1, more than 200 sessions, an ID twice, an `instance` other than 16
  lowercase hex, `kind`, `state`, `active` or `outcome` outside their sets. Unknown fields and
  unknown event kinds are ignored. The cursor is opaque (1 to 64 printable ASCII, sent back as
  it came).
- `folder` checked as `--folder` (absolute, no control character, a local drive); one that fails
  is dropped, the window only ever gets the folder's last part. `title` and `program` as plain
  text. Shells are never offered and never sent to.
- `send`: the note's saved text, counted after Hangar's `clean_message` (ported in
  `to_hangar/text.rs`); more than 8000 characters, an empty text or a line posing as a message head
  are never sent. `source` is the note's title by the title rule, none for an untitled note. One
  send per window and second.
- `events`: only while a send of its own waits, or while the notes area is shown and a window read
  `sessions` in the last 60 s; `waitMs` 25000, one poll at a time, at least 250 ms a round, at
  least 5 s after a failed poll. `reset: true` drops the cursor and reads `sessions` again; a new
  `instance` drops the cards of the run before; two failed polls in a row without any Hangar
  clear every waiting card. Quitting cuts the poll short.

## Hangar Note's client of the team routes
Decision: [[0022-team-vaults]]; contract: Hangar's ADR 0036 (binding; [[team-routes-contract]]
was its draft). Code: `crates/hangar-note-core/src/to_hangar/team.rs`.
- Every call reads Hangar's `endpoint.json` anew and is one proven exchange: hello with a fresh
  nonce and no token, then `team/status`, `team/open` or `team/seal` with a new nonce and
  `teamToken`; the proof is keyed from `token` under `APP_KEY_LABEL`. `token` never goes to a team
  route. Known answer pinned in `team.rs`: token `0123456789abcdef` x 4, nonce
  `fedcba9876543210` x 4, path `/team/seal`, status 409, body `{"version":1,"error":"renewing"}`
  give `852e17548ea591a35c66ca1fbdc8c520c38d6da3d476fec6778cb56ddd91eda9`.
- Answers are checked whole (shapes in [[0022-team-vaults]]); a code counts only with its status,
  `from` only on the codes about the file in `from`, `retryMs` only on `busy`. `file` and `plain`
  are base64url without padding, decoded strictly (`data_encoding::BASE64URL_NOPAD`).
- At most one `team/open` and one `team/seal` at a time; a `busy` with `retryMs` holds the route
  back locally until the time is over. Requests above the limits (64 KiB status, 4 MiB open and
  seal, 64 entries, 2 MiB of files, `MAX_PLAINTEXT`) are never sent.
- `events`: the kind `team-changed` is read; the poll also runs while a team area was shown in the
  last 60 s (with the notes area shown) or a seal waits after `renewing`, `stale` or `busy`. A
  `team-changed`, a new `instance` and a Hangar gone after two failed polls send the event
  `team-changed` to the notes area, which asks `shared_status` again.
- Bodies, plaintexts and answers are held in `Zeroizing` buffers; nothing of them is logged.

## Hangar Note's client of the chat routes
Decisions: [[0050-ai-chat-in-a-note]], [[0056-every-model-in-the-chat]]; contract: Hangar's ADR 0052 (binding). Code:
`crates/hangar-note-core/src/to_hangar/chat.rs`.
- `POST /chat/models`, `/chat/start`, `/chat/next`, `/chat/cancel`, each with `version: 1`, one
  proven exchange with `token` like `sessions`. The list is read anew before every `start`.
- `POST /chat/catalog` (Hangar 0.25.0) is asked first: `providers` and all `models`, at most 512 KiB
  and 500 models. Only a 404 `unknown-route` leads to `/chat/models`, each time anew. `start` has the
  optional `effort`, sent only if that list names it for the model.
- `next` is a long poll: the cursor goes back as text; the text of an answer with `done: true` is
  appended before its `reason`. A failed poll is repeated with the same cursor, which reads the
  same text again.
- Errors: `unknown-route` (an older Hangar), `unknown-model`, `unknown-run` (404),
  `target-changed` (409, nothing was sent), `invalid` (400), `too-large` (413), `busy` (503, with
  or without `retryMs`).
- Every model of `models` has an opaque `target`, which `start` must name as the list showed it; a
  list without it counts as an older Hangar.
- Answers are checked whole; unknown added fields are ignored. `truncated` (the list is shortened:
  only local models are left out) and `lengthChecked` per model (`false` or absent: the server may
  cut a long prompt unnoticed, which the panel says for a long note) are read tolerantly.
  `unsupported-version` counts as an older or newer Hangar.

## Verified
- Tests in `crates/hangar-note-core/src/channel/` (2026-11-26, Windows 11): RFC 4231 vectors and the known
  answer above; the server's checks (wrong or missing token, foreign host, browser origin, 415,
  missing or malformed nonce, body limit, `GET`); hello without token, proof on errors; a squatter
  listener with a wrong proof sees only the hello, neither text nor token; 16 silent connections
  and a valid request gets 200; with 32 silent ones the oldest is closed for it; a read-only
  `capture` arrives as `read-only`; a 400 000-character capture over a real socket; nobody
  listening; on Windows a second socket with `SO_REUSEADDR` cannot bind the address, and
  `endpoint.json`'s DACL is protected with exactly SYSTEM and the user (no `BU`, `WD`, `AU`).
- Tests after the second security review (2026-11-26, Windows 11): hello and request on one
  connection, both proven, then EOF; a second hello on the same connection is the last; the client
  opens exactly one connection; a server that closes after a proven hello, or answers it with
  `Connection: close`, sees nothing but the hello (no token, no text); four threads sending
  complete hellos with `Connection: close` without pause, never reading or closing, and three
  valid exchanges among them get 200 (with the old order, head slot held during a 1 s linger, the
  same test fails with `NotProven`); 32 connections silent after their hello give way after
  250 ms; team routes refuse `token`, `/flush` refuses `teamToken`; `endpoint.json` needs two
  different tokens; storage failures over the channel arrive as codes without the file name; the
  label reads back as `S:AI(ML;;NWNRNX;;;ME)` through `LABEL_SECURITY_INFORMATION`, also after the
  file is replaced.
- Manual check on 2026-11-26: a file written by `write_atomic_owner_only` under `tests/.tmp/`
  shows in `icacls` SYSTEM and the user with `(F)` and
  `Mandatory Label\Medium Mandatory Level:(NW,NR,NX)` (German Windows: "Verbindliche
  Beschriftung\Mittlere Verbindlichkeitsstufe").

> [!question] Unverified
> That a process of low integrity is refused reading `endpoint.json` was not observed directly; it
> follows from the label and Windows' mandatory integrity check. Errno values on macOS and Linux
> were not run (the Unix test runs in CI only).

- Manual run on Windows 11 on 2026-11-26 with a development root under `tests/.tmp/`:
  `endpoint.json` with `pid`, `icacls` shows SYSTEM and the user only; `hangar-note capture` from a
  pipe exits 0 and the note is found by `search`; an independent Python client verified the proof
  of `/v1/hello` and of `search`, and got 415 for a hello without `Content-Type` and for
  `text/plain`; unknown command exits 2.
- Earlier manual run (phase 1): `create`, `search`, `excerpts`, wrong version (400), no token
  (401), `Origin` (403), `flush` (200), `open --shared --folder` forwarded to the running app.
