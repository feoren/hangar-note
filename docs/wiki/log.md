# Log

Append-only chronicle. Format: `## [YYYY-MM-DD] <ingest|query|lint|schema> | <title>`

## [2026-11-25] schema | Wiki created
Structure set up following the LLM Wiki pattern (Karpathy): raw/, raw/assets/,
pages/{sources,components,platforms,concepts,decisions,syntheses}, overview.md, index.md, log.md,
CLAUDE.md (schema, modeled on the Hangar wiki).

## [2026-11-25] ingest | LLM Wiki pattern
Saved the gist as raw/2026-11-25-llm-wiki-pattern.md and created pages/sources/llm-wiki-pattern.md
and pages/overview.md. Index updated.

## [2026-11-25] schema | ADR 0001 foundation
Created pages/decisions/0001-foundation.md (accepted): sticky notes on the desktop, window model,
storage, editor, colors, code layout, non-goals. Updated index.md and pages/overview.md.

## [2026-11-26] schema | ADR 0002 takeover of Hangar's notes
Created pages/decisions/0002-hangar-notes-takeover.md (accepted, storage in place by the owner's
choice). Marked the non-goals of pages/decisions/0001-foundation.md as superseded in part. Updated
index.md and pages/overview.md.

## [2026-11-26] schema | ADR 0002 handover marker
Added the handover marker `notes/.handover.json` (read only until Hangar writes it) and the
development root `HANGAR_NOTE_NOTES_ROOT` to pages/decisions/0002-hangar-notes-takeover.md.

## [2026-11-26] schema | Phase 1 of ADR 0002 as built
Added the section "Phase 1 as built" to pages/decisions/0002-hangar-notes-takeover.md (deviations
with reasons). Created pages/concepts/hangar-notes-format.md and pages/syntheses/local-channel.md.
Noted in pages/decisions/0001-foundation.md that its own storage is replaced. Updated index.md and
pages/overview.md.

## [2026-11-26] schema | ADR 0002 channel proof and hardening
Added the server proof (`/v1/hello`, HMAC over nonce, status and body) and the shared hardening
rules to the local channel section of pages/decisions/0002-hangar-notes-takeover.md, after the
security review of phase 1.

## [2026-11-26] query | Usability pass of the notes area
Created pages/syntheses/usability-pass.md (review findings and own findings with change and
reason). Updated index.md.

## [2026-11-26] schema | Phase 1 hardening after the security and acceptance reviews
Extended "Phase 1 as built" in pages/decisions/0002-hangar-notes-takeover.md: ADR 0001's store
given up without a migration, CRLF to LF on saving, debug starts rewriting `install.json`, and the
hardening (server proof, connection slots, owner-only `endpoint.json`, `SO_EXCLUSIVEADDRUSE`,
`Zeroizing`, 415, navigation filter, capture exit codes and guard, stable IDs, no links followed,
development root check, "Always on top" of the notes area). Rewrote
pages/syntheses/local-channel.md for the new contract (proof, exit codes, checks, slots).

## [2026-11-26] update | Leaving an unsaved note, copying through the backend
Added "Leaving an unsaved note" to pages/decisions/0001-foundation.md (refused first with "Copy as
Markdown", a second try within 10 s leaves, as "Quit" does) and the backend command `copy_text`.
Moved both open items of pages/syntheses/usability-pass.md to "Resolved after the pass".

## [2026-11-26] schema | ADR 0002 team operations instead of the ring
Replaced `team/ring` by the operations `team/open` and `team/seal`, so the notes key ring never
leaves Hangar; added the integrity label, one connection per exchange, a separate team token and
fixed storage error codes, after the second security review.

## [2026-11-26] update | Channel after the second security review
Added to the section "Phase 1 as built" of pages/decisions/0002-hangar-notes-takeover.md how the
integrity label, one connection per exchange, the slot release before answering, the team token
and the storage codes (now with `not-found`) were built. Updated pages/syntheses/local-channel.md:
`teamToken`, scopes, keep-alive after the hello, grace and linger times, a table of the storage
codes per platform, new verified tests and the manual `icacls` check.

## [2026-11-26] ingest | Wikipedia: Versionsnummer
Saved the German Wikipedia article "Versionsnummer" (revision 267798157) as
raw/2026-11-26-versionsnummer-wikipedia.md and created pages/sources/version-number-wikipedia.md.
Created pages/decisions/0003-version-scheme.md (accepted): Hangar's scheme `X.Y.Z-B`, internal
`X.Y.Z+B`, build number set only when building, no `buildNumberBase`, the code carries the
upcoming version, `src/changelog.json` in 12 languages, `src/versionSync.test.ts`, the rules for
the release script. Updated index.md and pages/overview.md.

## [2026-11-26] schema | ADR 0002 conditions for team operations
Recorded the five conditions agreed with Hangar for `team/open` and `team/seal` (verdict with the
plaintext, exact write rule without fallback, size and rate limits, known vaults only, separate
token on one connection) in pages/decisions/0002-hangar-notes-takeover.md.

## [2026-11-26] query | Direction A as built
Added the section "Direction A as built" to pages/syntheses/usability-pass.md: title menu, color
filter behind one button, row tools and row context menu, the note as a page, one notice place in
the footer (src/notices.ts), error sentences per code (src/errors.ts), the calm sticky note with its
drag strip, the motion table. Recorded the changed windows in pages/decisions/0001-foundation.md.

## [2026-11-26] query | Review of direction A
Recorded three fixes from the review of the build (row meta under the tools, notices at 320 px,
slim scrollbars) in pages/syntheses/usability-pass.md.

## [2026-11-26] schema | ADR 0004 switchable looks
Created pages/decisions/0004-switchable-looks.md (accepted): the owner asked for all three design
directions to be built in, as one setting over one shared notes area. Index updated.

## [2026-11-26] query | Rework of direction A, looks B and C as built
Added the sections "Rework of direction A" (single title, short warning, focus after back and after
a notice, the note on the desktop named, new notes listed at once, trash rows like list rows,
project names only in All) and "Looks B and C as built" (one logic in `src/useNotesArea.tsx`, three
layouts, the look setting, paper's cards and sheet, hangar's three columns and status bar, the
sticky note per look, contrast per surface, the check in the real window) to
pages/syntheses/usability-pass.md. Index entry updated.

## [2026-11-26] query | Acceptance review of looks B and C
Added what the acceptance review found and fixed in the real window (a tick on a card racing the
opening of its note, the paper scopes breaking into a column, the hangar note header overflowing
between 760 and about 1000 px, the sheet's focus trap) to pages/syntheses/usability-pass.md.

## [2026-11-26] query | Rework of looks B and C
Added the section "Rework of looks B and C" (the card fade only on overflow, the hangar progress
shown once, the trash per look with Escape back, grid keys by column, the sticky window titled
after its note) to pages/syntheses/usability-pass.md.

## [2026-11-26] query | Backend fixes of the complete security review
Recorded the backend findings B1 to B10 as built: the capture written by the backend before the
channel answers, the atomic editor rule, log lines without titles or paths, fixed error codes for
every error, wiped head buffers, the tray texts from the notes area, invisible characters out of
sticky window titles, note versions against changes from outside, the license allowlist. Updated
pages/syntheses/local-channel.md (capture, memory of tokens, log), the "Phase 1 as built" section of
pages/decisions/0002-hangar-notes-takeover.md, and added "Updater rules for the first release" to
pages/decisions/0003-version-scheme.md.

## [2026-11-26] query | Content Security Policy and the style nonce
Added the section "Content Security Policy" to pages/decisions/0001-foundation.md: the policy of
finding F1, why CodeMirror's style elements carry Tauri's per-load style nonce instead of
`'unsafe-inline'`, with the places in Tauri 2.12.7 (`src/manager/mod.rs`, `set_csp`,
`replace_csp_nonce`, `get_asset`) and style-mod 4.1.5 that show it, and why the dev server shows
no policy.

## [2026-11-26] query | Quiet refusal of a sticky note's menu texts
Added to B6 in the "Phase 1 as built" section of pages/decisions/0002-hangar-notes-takeover.md: a
sticky note whose menu texts are refused gets `not-allowed` without a log line
(`AppError::LabelsKept`); refusals of other windows are still logged.

## [2026-11-26] query | Proof binds the path; findings L1 to L4
Contract 1 changed before it was frozen (agreed with Hangar): the server proof is now
`HMAC(key, nonce || path || status || body)`, path as sent and routed on. Updated the "Server proof"
section of pages/syntheses/local-channel.md (with the new known answer) and the "Local channel"
section of pages/decisions/0002-hangar-notes-takeover.md. Also from the same review: `capture` counts
only a proven answer with `"ok": true` (L1); notes, export and sticky titles share one naming rule
in `naming.rs`, which drops invisible characters but keeps joiners and variation selectors inside
emoji sequences and Persian or Indic spelling (L2); renames, deletes and restores never replace a file (`fsio::rename_no_replace`, L3); request
and answer bodies land in one wiped buffer of their exact length (L4).

## [2026-11-26] update | B3 log scope confirmed by Hangar
Hangar writes no log file and will start Hangar Note with null stdio, so no Hangar path keeps
Hangar Note's log lines; noted under B3 in pages/decisions/0002-hangar-notes-takeover.md.

## [2026-11-26] update | Shared notes folder, contract "notes-shared 1"
Owner decision: Hangar and Hangar Note both write Hangar's private notes, at once and without a
handover. Added pages/decisions/0005-shared-notes-folder.md (options, the scope lock
`<scope>/.lock`, version checks, the one-second poll, residual risk until Hangar adopts it). Marked
the single writer, the handover marker and the read-only phase in
pages/decisions/0002-hangar-notes-takeover.md as superseded (text kept). Updated
pages/concepts/hangar-notes-format.md (layout, two writers), pages/overview.md,
pages/syntheses/local-channel.md (exit code 3) and index.md.

## [2026-11-26] update | Navigation rework of the notes area
Added the section "Navigation rework" to pages/syntheses/usability-pass.md: one sidebar in every
look (areas with counts, projects by folder name, colors, trash, settings), arrow keys and
Ctrl+1 to Ctrl+9, the folded sidebar below 760 px, the start on "All notes", guiding empty areas,
the "Read only" chip in place of the banner, and following changes outside without a click. Noted
the new widths in pages/decisions/0004-switchable-looks.md.

## [2026-11-26] update | Contract "notes-shared 1" adopted with amendments
Hangar and the owner adopted the contract with amendments; implemented on Hangar Note's side.
Added the section "Amendments" to pages/decisions/0005-shared-notes-folder.md: atomic writes retry
the rename on Windows for at most 1 s while the target is held open, never in place, temp files
`.<name>.<pid>.<n>.tmp` removed on failure and skipped with every dotfile and `*.tmp` by lister and
watcher (2); the note version is the SHA-256 of the content, checked and written under the scope
lock (3); untrusted index entries skipped, links and reparse points never followed, broken index
files never rewritten, unknown fields kept on every rewrite. Updated
pages/concepts/hangar-notes-format.md, the note on unknown fields in
pages/decisions/0002-hangar-notes-takeover.md and index.md.

## [2026-11-26] update | Levels and a sidebar that folds away
Added the section "Levels and a sidebar that folds away" to pages/syntheses/usability-pass.md:
the level tabs Private, Project (Hangar's project, switchable, stored as lastProject) and Team (an
empty state until Hangar is connected), the sidebar folded away with its button or Ctrl+Shift+S
and resized on its edge (sidebarOpen, sidebarWidth in settings.json), "New note" per level and the
start level. Noted the new hangar-look width rule in pages/decisions/0004-switchable-looks.md.

## [2026-11-26] update | Security review of contract "notes-shared 1"
Implemented Hangar's security review on Hangar Note's side. Added "2026-11-26: security review of
the contract" to the amendments of pages/decisions/0005-shared-notes-folder.md: the scope lock is
opened without FILE_SHARE_DELETE and without following links (also while creating it), checked by
file identity after locking and retried within the 2 s wait (L1), refused with more than one name
(L2); valid JSON of unknown version or shape stays byte for byte, only non-JSON folder.json and
trash.json are set aside as `<name>.broken-<millis>` without replacing an existing copy; stale
`.<name>.<pid>.<n>.tmp` files older than 10 minutes are swept when a scope is opened for writing.
Pinned the stable_id test vector of Hangar's ADR 0022 (identical derivation, nothing differed) and
noted that colors of notes whose random IDs only a lost index knew are not salvaged.
Updated pages/concepts/hangar-notes-format.md and index.md.

## [2026-11-27] update | Colors as a category list, Hangar's header and a clean notes area
Added the section "Colors as a category list, Hangar's header and a clean notes area" to
pages/syntheses/usability-pass.md: the sidebar's colors as rows with swatch, name and count (counts
of the shown list; per-scope counts would need a backend command), show all, a folding section,
rename in place; Hangar's header with the app menu (File, Edit, View, Help), logo, version and beta
badge; the levels inside the sidebar; no bars above or below the notes, notices as a floating
toast, a floating button for the folded sidebar.

## [2026-11-27] update | Security review of the shared notes folder
Added the amendment "2026-11-27: security review of the shared folder" to
pages/decisions/0005-shared-notes-folder.md: cleaned titles, 5000 entries and a byte budget per
index, reads without the scope lock, migration under the lock, hardened `.writer.lock`, bounded
listings, duplicate entries dropped, shortened arguments in the log. Updated index.md.

## [2026-11-27] update | Look switch, a calmer sidebar and widths that follow the window
Added the section "Look switch, a calmer sidebar and widths that follow the window" to
pages/syntheses/usability-pass.md: a look switch at the top right of the notes in every look, the
calm note bar always visible, list, page, search, cards, sheet, trash and settings widths that
follow the window, the sidebar's "Project folders" section, uniform headings and rows, level tabs
with marks, a default sidebar width of 248 px.

## [2026-11-27] update | "Calm" removed, paper opens a note only by choice
Added the amendment "2026-11-27: Calm removed, paper opens a note only by choice" to
pages/decisions/0004-switchable-looks.md (two looks, default hangar, a stored "calm" reads as
hangar, hangar's narrow layout, one drag header on the sticky note, the paper sheet rule) and the
section "Two looks and a paper sheet only by choice" to pages/syntheses/usability-pass.md. Updated
index.md.

## [2026-11-27] update | Sidebar footer, round fold button, one head line, tinted rows
Added the section "Sidebar footer, round fold button and one head line" to
pages/syntheses/usability-pass.md: icon footer with a light and dark switch, Hangar's round fold
button on the head line's crossing, the head line through every column, the chosen row in its
note's color. Updated index.md.

## [2026-11-27] update | Status line under the note
Added the section "Status line under the note" to pages/syntheses/usability-pass.md: line,
column, selection and character count in a thin line in the note's color below the notes area's
page and the sticky note, counted as grapheme clusters, reported by the editor's `onCursor`.
Updated index.md.

## [2026-11-27] update | Status line review
Updated the section "Status line under the note" in pages/syntheses/usability-pass.md: the notes
area's status line takes the sidebar footer's height (`--foot-height`), counts use singular and
plural pairs (`pluralKey`), notices float above the status line.

## [2026-11-27] query | Release process
Added pages/syntheses/release-process.md: the release script `tools/release.py` (build with
`--version`, publish on Forgejo first and on GitHub later, `--next`), the safety rules taken from
Hangar, the rules for two targets and unsigned builds. Added the addendum of 2026-11-27 to
pages/decisions/0003-version-scheme.md (installer name with a hyphen, no `latest.json` while
there is no updater, English release notes, unsigned only with `--allow-unsigned`). Updated
index.md.

## [2026-11-27] update | Note list width
Added the section "Note list width" to pages/syntheses/usability-pass.md: the note list's edge is
a separator like the sidebar's (one component, one width logic in `src/columnWidth.ts`), 240 to
640 px, the note keeps 328 px, `listWidth` in settings.json is `null` while the list follows the
window; the edges' accent line now lies on the border.

## [2026-11-27] update | Paper's search and "+" as in Hangar
Added the section on paper's search and "+" to pages/syntheses/usability-pass.md:
paper's top row uses Hangar's search field and "+" (32 px field, 34 px button), the field up to
420 px, and the field's border shows the focus in both looks.

## [2026-11-28] update | Sync through Hangar Drive
Added pages/decisions/0006-sync-through-hangar-drive.md: Hangar Note's side of contract
"drive-local 1" (owner decisions, client, phases, worker, the window interface, deviations, pinned
proof vectors, tests against a fake Drive). Added the amendment of 2026-11-28 to
pages/decisions/0005-shared-notes-folder.md (Drive as a third writer, section 10 of Drive's
ADR 0003, checked in the code) and a pointer in pages/decisions/0001-foundation.md. Updated
index.md.

## [2026-11-28] update | Drive client security follow-ups
Added the hardening after the security review (N1 to N3, H1, H2), the new tests and the check of
tauri's `local_data_dir` to pages/decisions/0006-sync-through-hangar-drive.md; softened the
statement about shutdown on Windows.

## [2026-11-28] update | Drive client review fixes
Corrected pages/decisions/0006-sync-through-hangar-drive.md after the acceptance review: both of
Drive's files are read through `fsio::read_capped_wiped`; a proven `503 busy` keeps the last state
like a busy hello; quitting cuts a wait for an answer short within 100 ms, a hello within its 5 s
deadline.

## [2026-11-28] update | Drive status in every window, cancellable hello
pages/decisions/0006-sync-through-hangar-drive.md: recorded that every window may read the IDs
of all synced notes through `drive_sync_status`, and why; the hello of a Drive exchange is now
cancellable as well, so quitting does not wait for a port holder that never answers.

## [2026-11-28] update | README screenshots
pages/syntheses/release-process.md: added the README screenshot step (`pnpm readme:shots`,
`tools/readme-shots/`) and the list of the seven current scenes, and why the images are not
rendered again after the build. Updated index.md.

## [2026-11-28] update | Regular releases by default
pages/syntheses/release-process.md: releases are regular releases from 0.2.0 on, because GitHub
shows no release in the repository's Releases box while every release is a pre-release; v0.2.0
was switched to a regular release.

## [2026-11-28] update | Channel waits for a head thread
pages/syntheses/local-channel.md: with every head thread busy and none silent, a connection now
waits up to 2 s for one instead of being closed unanswered, and the request after a hello goes
first. Measured: the flood test failed about once in 40 runs (the valid hello was reset at
accept); after the change 0 of 460 runs, 400 of them 16 at a time.

## [2026-11-28] update | Request after a hello keeps its head thread
pages/syntheses/local-channel.md: the request after a proven hello no longer gives its head slot
back and asks for a new one; it keeps the head thread of its connection and rejoins the open
slots at once. Before, a waiting new connection could take the freed thread first and the hello's
answer could wait up to 2 s more, under a flood past the client's 5 s hello time (security review
N1, N2). The precedence of waiting requests after a hello is gone with it.

## [2026-11-28] update | Hangar Drive sign in the title area
pages/decisions/0006-sync-through-hangar-drive.md: the view carries `pending`, the active notes of
every scope Drive has not answered `synced` for (too large notes left out, 0 outside `active`),
counted in the backend because a window knows only the notes it lists; the new sign
(`DriveSign.tsx`) beside the look switch and in every sticky note's header maps the view to
syncing, synced, quiet or problem, with a bubble for its sentence. Contract "drive-local 1"
unchanged. Updated index.md.

## [2026-11-28] update | Every item state of Drive counted
pages/decisions/0006-sync-through-hangar-drive.md: Drive's item states map to `ItemAnswer`
(synced, on its way, paused or offline, conflict, not syncing); the view also carries `paused`
and `conflicts`. A `notSynced` note, an unknown state or a path Drive left out is no longer read
as on its way, so it cannot keep the sign running; a conflict shows the orange sign, a pause the
quiet one. Found in the acceptance review.

## [2026-11-28] update | Core crate without Tauri
Everything that does not need Tauri moved from `src-tauri/src/` to its own crate
`crates/hangar-note-core/` (`hangar_note_core`, a path dependency of the app, no Cargo workspace,
version fixed at 0.0.0 and never published, so the release script and `src/versionSync.test.ts`
keep reading only the app's version files). `src-tauri/src/` keeps the Tauri binding:
`commands.rs`, `windows.rs`, `tray.rs`, `lib.rs` and `main.rs`. Code references updated in
pages/concepts/hangar-notes-format.md, pages/decisions/0001-foundation.md to
0006-sync-through-hangar-drive.md and pages/syntheses/local-channel.md; references to Hangar's own
`src-tauri/src/` and the historical `store.rs` kept as they were.

## [2026-11-28] ingest | Native Windows interface measured and decided
Measured the shipped 0.2.0 (WebView2) and a native sticky note spike (Win32, RichEdit, GDI or
Direct2D header) and filed it as raw/2026-11-28-native-ui-measurement.md with
pages/sources/native-ui-measurement.md. Added pages/decisions/0007-native-windows-ui.md (the
owner's decision: Rust only, no WebView) and pages/syntheses/native-parity.md (the parity list and
milestones). Updated index.md.

## [2026-11-28] update | UI texts in shared JSON files (M0a)
The dictionaries moved from `src/i18n.ts` to `i18n/<language>.json` at the repository root, one
flat object per language with the same keys as before. `src/i18n.ts` imports them and keeps its
API; `MessageKey` now comes from the English file. The Rust core reads the same files in
`crates/hangar-note-core/src/i18n.rs` (embedded with `include_str!`, keys as the enums `Key` and
`Plural` generated by `build.rs` from `i18n/en.json`, plural forms, placeholders, language choice,
English as fallback). pages/syntheses/native-parity.md: the rows for languages, keys,
placeholders, plural rules and language detection marked done; pages/syntheses/local-channel.md
points to the new files.

## [2026-11-28] update | Frontend logic ported to the core (M0b)
The pure logic of the windows moved into `crates/hangar-note-core/src/ui/` as Rust modules
without GUI types: note text, titles and scopes, colors with contrast, notices, leave anyway, the
saver as a state machine, the file version, column widths, looks and the paper rule, menus, cursor
statistics, error texts and the step of relative times. Each module's tests repeat the Vitest
cases of its source with the same inputs and expectations. Text positions are UTF-16 code units,
as JavaScript and RichEdit count them. New dependencies of the core: `regex-syntax` (only the
General_Category tables, for `\p{L}` and `\p{M}`) and `unicode-segmentation` (grapheme clusters),
both already in the app's tree. pages/syntheses/native-parity.md: the ported rows of "Logic that
moves from the frontend to Rust" marked done (`x`), each with its module.

## [2026-11-28] update | Native foundation as its own binary (M0c)
New crate `crates/hangar-note-win/` (binary `hangar-note-win`, version 0.0.0, not published, its
own Cargo.lock, no workspace) on the core: Win32 window base with handler objects and a guarded
window procedure, Per-Monitor DPI v2 from an embedded manifest with a runtime fallback, DPI
arithmetic, double-buffered GDI drawing, the app tokens of both schemes (a test compares them
with `src/styles.css`), the system scheme from `AppsUseLightTheme` with `WM_SETTINGCHANGE` and the
dark title bar, a single instance with names apart from the Tauri app's, and UI Automation
fragments for self-drawn controls. The demo window (`--demo`) measured 10.6 MB working set,
2.1 MB private bytes and 35 ms to the first paint. pages/syntheses/native-parity.md: M0 parts
marked done, the hybrid plan replaced by a separate binary.

## [2026-11-28] ingest | Native demo measurement and the process boundary
Measured the release build of `crates/hangar-note-win` at 091d04b again and filed it as
raw/2026-11-28-native-demo-measurement.md with pages/sources/native-demo-measurement.md (10.6 MB
working set, 2.1 MB private bytes, first paint 37 ms, 204,288 bytes). Added an addendum to
pages/decisions/0007-native-windows-ui.md: two programs with no channel between them, sharing only
the notes folder and its locks; the native app is a development build until the switch.
pages/syntheses/native-parity.md: milestone intro, M1 and M2 rows follow the addendum, the tao
spike note and the contradiction note are gone, the figures point to the new source. Updated
index.md.

## [2026-11-28] ingest | Native note editor on RichEdit (M1a)
Built the note editor of milestone M1a and filed its measurement as
raw/2026-11-28-native-editor-measurement.md with pages/sources/native-editor-measurement.md
(17.7 MB working set, 2.9 MB private bytes, first paint 62 ms; the undo probe; 1 MiB timings; UI
Automation). New decision pages/decisions/0008-native-editor-on-richedit.md: `pulldown-cmark` as
parser, styling through the Text Object Model inside `Undo(tomSuspend)` with only changed runs and
an idle-time budget, task boxes drawn over the marker in the background color, plain text paste,
the key policy, layout and accessible name. pages/syntheses/native-parity.md: the editor rows,
the editor shortcuts, the read-only accessibility row and four hardest parts marked done, the
RichEdit note partly verified, a note on M1 in two steps. Updated index.md.
Review rework: sub- and superscript marks styled as lezer does, monospace only inside the code of a
fence, Enter and Shift+Enter outside lists through `newline_and_indent` and Backspace in pure
indentation through `delete_indent_backward` (ports of `@codemirror/commands` 6.11.1, a probe line
`enter_keeps_indent`), the checkbox row of native-parity split into the drawn box (done) and the
label "Done" for screen readers (open, an option for M6 in
pages/decisions/0008-native-editor-on-richedit.md).

## [2026-11-28] ingest | Native sticky note window (M1b)
Built the sticky note window and the app around it in `crates/hangar-note-win` and filed its
measurement as raw/2026-11-28-native-sticky-measurement.md with
pages/sources/native-sticky-measurement.md (one sticky note 19.9 MB working set and 3.3 MB private
bytes, ten 20.5 MB and 3.7 MB; the probe with 11 checks; UI Automation; a read-only RichEdit that
refused its text, fixed in the editor). New decision pages/decisions/0009-native-sticky-window.md:
the process model, one worker thread, the frame, the head, saving and closing, places per monitor,
read-only without writes, isolated checks and the `dev-root` feature. The window title moved into
the core (`ui::titles::sticky_window_title`). pages/syntheses/native-parity.md: the M1b rows of the
sticky note window, window sizes, shortcuts, commands, events and the threading row marked done,
the sign-out row built but left open until a real sign out is measured, partial rows annotated, the milestone note in three steps. Updated
pages/overview.md and index.md. Hardened the core for it, recorded in the decision's read-only and
development root items: a read-only start opens `meta.json` with `MetaWrites::Refused`, so the
store itself refuses every write and leaves an unreadable file byte for byte (the Tauri app keeps
its places with `MetaWrites::Deferred` and sets such a file aside only on its first write), and a
development root in Hangar Note's own data folder is ignored like one in Hangar's.

## [2026-11-28] schema | notes-shared 1: temporary names, line separators, device names
Added the amendment "2026-11-28: temporary names, line separators and device names" to
pages/decisions/0005-shared-notes-folder.md: N5, the temporary file of an atomic write carries at
most the first 64 bytes of the target's name, cut at a character boundary (`fsio::atomic_temp_name`,
tests `temp_names_carry_at_most_64_bytes_of_the_name`, `a_name_close_to_255_bytes_is_written_atomically`,
`a_note_with_a_name_close_to_255_bytes_saves`, the last two failing without the cut); H1, U+2028 and
U+2029 count as control characters wherever a title is checked or cleaned up
(`naming::is_title_control`, tests in `naming.rs`, `notes.rs` and `ui/titles.rs`); N6, the device
names Windows reserves, written down as `naming::is_reserved_on_windows` already implements them.
Updated index.md.

## [2026-11-28] ingest | Finished native sticky note (M1c)
Built milestone M1c in `crates/hangar-note-win` with its core parts and filed its measurement as
raw/2026-11-28-native-sticky-finish-measurement.md with
pages/sources/native-sticky-finish-measurement.md (one sticky note 20.2 MB working set and 3.4 MB
private bytes, ten 20.8 MB and 3.6 MB; the probe with 20 checks after two fixes; the number
formats of `Intl.NumberFormat`; UI Automation). Added the addendum M1c to
pages/decisions/0009-native-sticky-window.md: menu and formatting bar as child windows, the message
stack, "All notes" left out until M3b, color and on top only for the window while read only,
`stickyLineNumbers` in `settings.json`, the number format table, the move cursor and the relayed
drag tooltip, becoming writable at runtime, following `settings.json`, no loading state, the static
Drive sign. pages/syntheses/native-parity.md: the M1c rows marked done, partial rows annotated, the
milestone note and the open point on line numbers. Updated pages/overview.md and index.md.

## [2026-11-28] schema | Two apps, one settings.json and meta.json
Both stores now read their file anew before each change and apply only their own change to it
(read, modify, write; `meta.json` per entry and field, `settings.json` per field), under a short
OS lock on `.settings.json.lock` or `.meta.json.lock` beside the file (`fsio::take_lock`, the
loop the scope lock uses). Before, the Tauri app wrote its copy from the start back and so reset
`stickyLineNumbers` with every settings change. Added the read-only amendment "Two apps, one
file" and the line numbers row to pages/decisions/0009-native-sticky-window.md, including that the
Tauri app up to 0.2.0 drops `stickyLineNumbers`; adjusted the line numbers row and open point of
pages/syntheses/native-parity.md.

## [2026-11-29] schema | Stay on Tauri 2
The owner decided to keep Hangar Note on Tauri 2 and drop the native Windows interface, which
looked far worse than the Tauri app. Added pages/decisions/0010-stay-on-tauri.md (accepted).
Set pages/decisions/0007-native-windows-ui.md and pages/decisions/0008-native-editor-on-richedit.md
to superseded with a banner; marked pages/decisions/0009-native-sticky-window.md as partly
superseded and added the addendum "2026-11-29" with the rules that stay (read-only `meta.json`,
read, modify, write of `settings.json` and `meta.json` under a lock, `stickyLineNumbers`, the
development root refusal, the shared sticky title). Marked pages/syntheses/native-parity.md as a
record. The native measurements stay as sources. Code: `crates/hangar-note-win` removed, the
core's native-only modules (`ui/` except `titles.rs`, `drive/sign.rs`) and the dependencies
`pulldown-cmark`, `regex-syntax` and `unicode-segmentation` removed. Updated pages/overview.md
and index.md.

## [2026-11-29] schema | Native-only core APIs removed
After the review of the move back to Tauri, the core's APIs that only the native app called went
too: `MetaWrites::Refused`, `WhileReadOnly`, `MetaError::ReadOnly` and `MetaStore::allow_writes`
(`open_notes_with` became `open_notes`, read only now always `Deferred`), `SettingsStore::reload`,
the `stickyLineNumbers` field of `settings.json` (the Tauri app keeps its line numbers in the
webview's storage), and in `i18n.rs` language detection, plural forms and native names. Updated
the Decision and Consequences of pages/decisions/0010-stay-on-tauri.md and the addendum
"2026-11-29" of pages/decisions/0009-native-sticky-window.md to this state.

## [2026-11-29] query | Categories decided and built
Owner request: categories of his own, a note in several, pills above the colors, filled by
dragging a row. Filed pages/decisions/0011-categories.md (storage in `categories.json`, read only,
notes that change, scopes, order, names, filter, filing, commands) and built it. Updated
pages/concepts/hangar-notes-format.md (Hangar Note's own data files) and index.md.

## [2026-11-29] ingest | WebView2 memory levers inside Tauri
Read where the WebView2 memory sits and what Tauri 2.12 lets the app change; filed
raw/2026-11-29-webview2-memory-code-reading.md and pages/sources/webview2-memory-code-reading.md.
Built the levers and wrote them down as the addendum "2026-11-29" of
pages/decisions/0010-stay-on-tauri.md: the hidden notes area closes for real after five minutes,
its memory in the backend, hidden or minimized windows make WebView2 invisible with the memory
target low, one dictionary per window, `HANGAR_NOTE_DATA_DIR` and `tools/memory_probe.py` for
isolated measurements. Not measured yet: an installed Hangar Note was running. Updated index.md.
Updated pages/overview.md (open question on memory use).

## [2026-11-29] query | Rework after the security review of the WebView2 levers
`HANGAR_NOTE_DATA_DIR` takes only test data now: a missing or empty folder (created and marked
with `.hangar-note-test-data`) or a marked one; mapped network drives are refused too. The hidden
notes area's waits run on one thread (`HubTimer`) instead of one per hiding.
`tools/memory_probe.py` hands values to PowerShell through the environment and checks `--label`
before writing anything. Updated the addendum of pages/decisions/0010-stay-on-tauri.md.

## [2026-11-29] schema | lint fixes without a separate approval
On the owner's request to tighten the instruction files, the lint workflow in `CLAUDE.md` of the
wiki now reports its findings, fixes them and names the fixes in the report, in line with the
project's rule to work autonomously. Changes to a decision's status or to `raw/` stay out of a
lint fix. Pages changed: `CLAUDE.md` (schema).

## [2026-11-29] query | search hits carry categories
Answering Hangar's question on the next phase 2 step: the channel's `search` hits carry
`categories` since ADR 0011 (unreleased after 0.2.0); [[local-channel]] now names the field and
that clients ignore unknown fields. Pages changed: `pages/syntheses/local-channel.md`.

## [2026-11-29] ingest | WebView2 memory measurement
Measured the levers of the addendum "2026-11-29" of pages/decisions/0010-stay-on-tauri.md with
`tools/memory_probe.py` in debug builds, before (2056498 with only the isolation) and after
(f30d4ed); filed raw/2026-11-29-webview2-memory-measurement.md with both JSON results and
pages/sources/webview2-memory-measurement.md. Tray only falls from 404.3 MB working set to
37.4 MB, a hidden notes area costs 72.1 MB less, visible windows barely change. Finding: one
renderer per live window, against the one shared renderer of
pages/sources/webview2-memory-code-reading.md, marked there as a contradiction. Replaced the
unverified saving in the ADR with the measured values and added the renderers as an open question.
Updated pages/overview.md and index.md.

## [2026-11-29] query | contract 1 additions for Hangar's phase 2
Three additive fields in contract 1, decided by the owner: `notesRoot` (`"hangar"` or
`"development"`, from the resolved root) in the proven hello and in `install.json`; optional
`source` on `capture` and `--source`, by the rule of a title, replacing the folder name in the
heading; optional `folder` on `capture`, landing in General. New known answers for both hello
bodies (Python `hmac`). Pages changed: `pages/syntheses/local-channel.md` (Files, Command line,
HTTP, Server proof, Routes, `capture`, new section "Additions after 0.2.0" with Hangar's routing
rule), `pages/decisions/0002-hangar-notes-takeover.md` (addendum 2026-11-29 with Hangar's phase 2
decisions), index.md.

## [2026-11-29] query | routing rule for Hangar made explicit
Acceptance review of the contract 1 additions: the rule for Hangar in
`pages/syntheses/local-channel.md` now says that `notesRoot` is also the only sign that `source`
and a missing `folder` are understood, that `hangar-note capture` does not check `notesRoot`, which
exit codes prove that nothing was written, and that the command may stay running as the app.
README command line updated for `--source` and the optional `--folder`.
The tilde joins the characters the capture heading escapes (`capture.rs` `heading_text`,
`src/noteText.ts` `headingText`), so a source or folder name with `~` keeps it in the title.

## [2026-11-29] ingest | a new note in one click
New decision `pages/decisions/0012-one-click-note.md` (accepted): `hangar-note new`, the Start menu
shortcut through Tauri's NSIS installer hooks, the process's AppUserModelID, the jump list, the
key combination Win+Alt+N for the whole system and the tray's left click. Own measurement filed as
`raw/2026-11-29-new-note-measurement.md` with `pages/sources/new-note-measurement.md`; Microsoft's
OneNote shortcut page as `raw/2026-11-29-onenote-shortcuts.md` with
`pages/sources/onenote-shortcuts.md`. Updated: `pages/syntheses/local-channel.md` (Command line),
`pages/overview.md`, index.md.

## [2026-11-29] ingest | Windows' own keyboard shortcuts
Microsoft's page of Windows keyboard shortcuts filed as `raw/2026-11-29-windows-shortcuts.md`
with `pages/sources/windows-shortcuts.md`: neither Win+Alt+N nor Win+Shift+Alt+N is one of
Windows' own documented shortcuts. Updated: `pages/decisions/0012-one-click-note.md`
(sources, Evidence), index.md.

## [2026-11-29] ingest | review of ADR 0012
Rework after the acceptance and security review: one gate for every `new`, an empty new note
removed without the trash on close, delete and quit and taken up again after a crash, the cold
title in Windows' UI language, a strict type for `set_new_note_shortcut`, the Start menu shortcut
no longer recreated in update mode. Updated: `pages/decisions/0012-one-click-note.md` (decisions
1, 2, 5, 7, 8, consequences), `pages/syntheses/local-channel.md` (Command line), index.md.

## [2026-11-29] ingest | the New note shortcut on the first update
Acceptance follow-up: the installer hook adds the Start menu shortcut once on the first update
that brings it (registry value `NewNoteShortcutOffered`), so installations of 0.2.0 or older get
it too, and still never brings back one the person deleted. Updated:
`pages/decisions/0012-one-click-note.md` (decision 2, consequences).

## [2026-11-29] update | README screenshots for 0.3.0
pages/syntheses/release-process.md: the current scene list. New scene `categories` (a note row
dragged onto a category pill, held as a real drag over the DevTools protocol); `settings` now
shows the key combination for a new note; `look-switch` left the README and its images were
deleted. The mock answers every command of `src/api.ts`. Updated index.md.

## [2026-11-29] update | Neutral name for the own Git server
pages/syntheses/release-process.md and index.md: the prose now says "the project's own Git
server" instead of the product name. The flag `--publish forgejo` and the variables `FORGEJO_URL`
and `FORGEJO_TOKEN` stay as written, because they are the interface of `tools/release.py`.

## [2026-11-29] ingest | CI workflow and its Linux dry run
New `.github/workflows/ci.yml` (check suite on Windows, macOS and Linux). Own measurement of the
Linux job under WSL filed as `raw/2026-11-29-linux-ci-dry-run.md` with
`pages/sources/linux-ci-dry-run.md`: core clippy fails on Linux with one `needless_bool` in
`is_link_meta`, all Rust tests pass without a display, the Python tool tests are Windows only.
Updated: `pages/syntheses/release-process.md` (new section Continuous integration), index.md,
`pages/overview.md`. The clippy finding is fixed in commit 247d150; clippy under WSL is clean.

## [2026-11-29] ingest | ADR 0013: the Hangar family
- New decision [[0013-hangar-family]]: Hangar's logo at the sidebar's project folders, the settings section "Hangar family", the `install.json` detection of Hangar and Hangar Drive (local drives only), the detached start without arguments with breakaway from a job, one call per app per second, COM before `ShellExecuteW`, the fixed product pages; the sisters' state on `install.json` and the open contradiction with Hangar Drive's ADR 0003.
- Pages changed: `pages/decisions/0013-hangar-family.md` (new), `index.md`.

## [2026-11-29] ingest | ADR 0006 amended by ADR 0013
- [[0006-sync-through-hangar-drive]]: "What Hangar Note never does" now says the sync never starts Drive; a dated amendment notes that only the settings' Hangar family row starts it, on the person's click, without arguments.
- Pages changed: `pages/decisions/0006-sync-through-hangar-drive.md`, `index.md`.

## [2026-11-29] query | Hangar's side of the local channel (phase 2)
- [[local-channel]]: new section "Hangar's side (phase 2)" with Hangar's proposal for its own server (endpoint.json, `sessions`, `send` as a waiting card only, `events` as a long poll), confirmed with three changes: its own proof label `hangar-app-channel-server`, no silent shortening past 8000 characters, and the event `send-settled` with `id` and `outcome`. Not built on either side yet.
- Pages changed: `pages/syntheses/local-channel.md`, `index.md`.

## [2026-11-29] ingest | ADR 0014: updates of the app
Own reading of the updater plugin, semver and the CLI's signer and NSIS template filed as `raw/2026-11-29-updater-code-reading.md` with `pages/sources/updater-code-reading.md`. New decision [[0014-updater]], amended after the acceptance and security review: HTTPS only with redirects, download capped at 200 MiB, old installer folders removed, "Last checked", relaunch without arguments, cryptographic verification of the signature in the release script, the deny.toml exception for `webpki-root-certs` (wasm32 only). [[0003-version-scheme]]: addendum (build metadata counts in the plugin, the updater as built, Authenticode postponed). [[release-process]]: section "Updater signing" with the verifier. Pages changed: those plus index.md.

## [2026-11-29] ingest | ADR 0013 amended: AppImage, sync roots, fresh environment
[[0013-hangar-family]]: on Linux an executable AppImage of either sister counts as its program; no sister is started and no own install.json written from a Hangar Drive sync root (agreed with Hangar Drive for all three apps); a started sister gets a fresh user environment. [[local-channel]]: install.json and debug builds in a synced checkout. Pages changed: those two plus index.md.

## [2026-11-29] ingest | Pinned notes, the note of today and templates
New decision [[0015-pin-today-templates]] (pins and the record of today's note in `marks.json`, own templates in `templates.json`, the note of today found by record then exact title and opened as a draft in the notes area, `todayTemplate`, eight hub commands). Review findings M1, N1, N2 and the quit rule for an empty note of today folded in. [[local-channel]]: "Command line" gains `today` (additive). Checked in the README harness (hangar and paper, 1296 and 760 px, light and dark, German).

## [2026-11-29] ingest | ADR 0016: open tasks and links between notes
Filed [[0016-open-tasks-and-links]]: the page of open tasks (core `tasks.rs`, `set_task_done` against the version read), links `[[Title]]` with their resolving rule, one click to follow, completion, "Create note", sticky notes through `follow_link` with a rate limit, and links rewritten only on a rename by the person in the notes area. Hangar's preview and editor read: no `[[` rule. Review findings folded in. Checked in the README harness (check scenes `tasks` and `links`). Pages changed: decisions/0016-open-tasks-and-links.md (new), index.md.

## [2026-11-29] decision | ADR 0017: quick search and a note from the clipboard
Filed [[0017-quick-search-and-clipboard-note]]: the quick search window built on demand (memory reasoning from [[webview2-memory-measurement]]), its capability, the clipboard note through the capture's path with the program in front as source and a peeking sticky note as feedback, defaults Win+Alt+F and Win+Alt+V. Review findings folded in: excerpts without Markdown, the version block read without alignment assumptions, clipboards marked by password managers left alone, a clipboard changed during the reading refused. The PowerToys and Game Bar shortcut sources are named in the ADR but not yet filed under `raw/`. Pages changed: decisions/0017-quick-search-and-clipboard-note.md (new), index.md.

## [2026-11-29] decision | ADR 0018: see-through sticky notes, arranging and finding lost ones
Filed [[0018-see-through-and-arranged-sticky-notes]]: the per-note "See-through when not in use" through transparent sticky windows and CSS opacity (layered windows rejected as unproven with WebView2), its storage in `meta.json` weighed against `marks.json`, the release gate with its fallback, "Arrange sticky notes" in the tray and the notes area, and lost windows found in physical pixels per monitor scale (read in tao 0.37.3 `init`, `position_on_monitor`, `on_create`; wry 0.57.4; tauri 2.12.7). Review findings folded in: `meta.json` is never written over a file that could not be read, a crashed renderer of a transparent note as a known risk. Checked in the README harness (check scene `see-through`, scene `sticky` now language neutral). Pages changed: decisions/0018-see-through-and-arranged-sticky-notes.md (new), index.md.

## [2026-11-29] ingest | Hangar's phase 2 built: known answers and rules as built
Hangar reported its side of phase 2 as built (its ADR 0035, not yet released). Its known answers for the label `hangar-app-channel-server` were computed again independently with Python and pinned in `proof.rs`. [[local-channel]]: section "As Hangar built it" (numeric ids, `invalid` for a send to a shell, `queue-full` counting towards the rate, at most 4 polls, opaque cursor, 256 events, unknown fields `bad-request`, folder filter on macOS and Linux, `HANGAR_DEBUG_CHANNEL`). Pages changed: syntheses/local-channel.md, index.md.

## [2026-11-29] decision | ADR 0019: earlier versions of a note
Filed [[0019-earlier-versions]]: earlier versions kept in Hangar Note's own data folder only, one file per version under `history/.lock`, never beside the notes or in a Hangar Drive sync root; when a version is made (the replaced text at most every 10 minutes, before a large deletion, before a restore, a change from outside when read), the limits, IDs through rename, trash, restore and deletion for good, privacy and the switch with "Delete all"; restoring through the normal write path against the version read; the page, the sticky note's request and the settings section. Review findings folded in: no history lock under the scope lock (a version is kept after the save, restore keeps the text now with no lock of the notes held), sweeps on a background thread, links refused in the folders between, known gaps. Checked in the README harness (check scene `versions`, English and German). Pages changed: decisions/0019-earlier-versions.md (new), index.md.

## [2026-11-30] decision | ADR 0020: sending a note to Hangar
Filed [[0020-send-to-hangar]]: Hangar Note as the client of Hangar's own channel (phase 2): a note's saved text goes to a running agent session as a waiting text pasted or discarded in Hangar, never to a shell; Hangar's counting rule and the 8000 character limit checked before sending, never cut; answers proved and checked as a whole; the waiting state and when it ends; polling only while needed on one thread; the commands per window. Review findings folded in: an open sticky note saves before the notes area sends, the worker's session read can be cancelled on exit, direction characters stripped from session titles, Hangar's own words (paste, discard, session) in all 12 languages. Checked in the README harness (check scenes `to-hangar` and `to-hangar-sticky`). [[local-channel]] records the client as built. Pages changed: decisions/0020-send-to-hangar.md (new), syntheses/local-channel.md, index.md.

## [2026-11-30] query | Contract draft for the team routes
New [[team-routes-contract]]: the exact contract Hangar Note proposes for `team/status`, `team/open` and `team/seal` on Hangar's channel, built from the five conditions of [[0002-hangar-notes-takeover]] and a reading of Hangar's code (`project_notes.rs`, `project_notes/seen.rs`, `project_notes/team.rs`, `hangar-team-crypto/src/notes.rs`, its ADR 0006 and ADR 0035) with file and line. Ten open questions for Hangar. Not agreed, not built. [[local-channel]] links it from the `team/...` row. Pages changed: syntheses/team-routes-contract.md (new), syntheses/local-channel.md, index.md.

## [2026-11-30] query | Hangar's solo vault format as built
New [[hangar-solo-vault-format]]: Hangar's shared project notes in solo mode read from its code at `eedbfa40` (folder layout, `vault.json`, keychain entry, note file and meta line, recovery code and code slot, flows, conflict rules), with Hangar's known answers as the test vectors of Hangar Note's `vault` module. Pages changed: syntheses/hangar-solo-vault-format.md (new), index.md.

## [2026-11-30] decision | ADR 0021: shared project notes in solo mode
Filed [[0021-solo-vaults]]: Hangar Note opens and writes Hangar's encrypted shared project notes without Hangar running: Hangar's crypto crates vendored unmodified, Hangar's keychain entry, turning on and unlocking with the recovery code, contract "shared-vault 1" (OS lock in the git common dir, version check, copy instead of overwrite, fail closed), conflict resolution under the lock, hardened git calls in a Job Object, the trash in the data folder, the commands, JSON forms, error codes and the event `shared-changed`. Two security reviews folded in (M1, N1 to N8, F1 to F3, H1, P1, P2). Checked in the README harness (check scenes `shared-setup`, `shared-locked`, `shared-unlock`, `shared-open`, `shared-page`). [[team-routes-contract]] is marked superseded by Hangar's ADR 0036. Pages changed: decisions/0021-solo-vaults.md (new), index.md.

## [2026-11-30] ingest | Command line forms for Hangar's notes panel
Built for Hangar's ADR 0037: `new --folder P` (the quick note of that project in the notes area, cursor in its text), `open --shared --folder P --note ID` (the shared note on its page; locked: the project with "Enter code" and the note once unlocked; off, a team's or any other line: the project with that line), both refusing relative, share and device folders and, for `--shared`, a missing folder or note or an ID that is no UUID. The notes area gets the request `openShared` with the scope key only. `install.json` gains the optional `commands` list (`new-folder`, `open-shared`), `version` stays 1. The channel's `/open` with `shared` is unchanged. [[local-channel]]: "Command line", `install.json` and "Additions after 0.2.0" item 4. Pages changed: syntheses/local-channel.md, index.md.

## [2026-11-30] decision | Amendments for the command line forms of Hangar's notes panel
[[0012-one-click-note]] gains "Amendment 2026-11-30: `new --folder`" (its Decision item 1 said `new` takes no options): with `--folder` it is the notes area's quick note of that project, without it nothing changes. [[0021-solo-vaults]], "Commands", gains `open --shared --folder P --note ID`, the request `openShared` and its handling. Pages changed: decisions/0012-one-click-note.md, decisions/0021-solo-vaults.md, index.md.

## [2026-11-30] decision | ADR 0022: team vaults through Hangar's team routes
Filed [[0022-team-vaults]]: Hangar Note opens and saves the notes of a team vault through Hangar's `team/status`, `team/open` and `team/seal` and the event kind `team-changed`, as Hangar's ADR 0036 fixes them; the `shared_*` commands serve both vault kinds. Client, store, window, texts in 12 languages and tests against a fake Hangar in the test. [[local-channel]] gains "Hangar Note's client of the team routes"; [[0021-solo-vaults]] notes the amendment of its team line. Pages changed: decisions/0022-team-vaults.md (new), decisions/0021-solo-vaults.md, syntheses/local-channel.md, index.md.

## [2026-11-30] decision | ADR 0022 amended after review
[[0022-team-vaults]] follows the review and the security review: a `by` Hangar answers that is too long or holds a control character names no copy and is never a refusal; the `events` poll tells the team area after a `reset` of the same run and after an idle time, and a new run of Hangar forgets the person's name; a refused save keeps the poll running for 90 s only; scans and the trash open one call's worth of files at a time; an edit never keeps a future time; a conflict copy found in place counts only with the intended title and text; leaving a shared note whose text cannot be saved stays with a warning and drops the text only on the person's second try. Pages changed: decisions/0022-team-vaults.md.

## [2026-11-30] decision | Search and colors of shared notes
[[0021-solo-vaults]] gains "Search and colors": the notes area's search and the quick search find the shared notes of the projects whose status opened them in this run (title hits first, 50 at most, plaintexts wiped, no index, no keychain, git or Hangar for a search), and each shared note takes one of the eight colors, kept in `meta.json` under `shared-<vault id>` by a read, modify, write under its lock, carried through the trash, copies and moves. [[0022-team-vaults]] points to it: a team vault is searched by the titles of the scan cache only, so a search costs Hangar no `team/open`. Pages changed: decisions/0021-solo-vaults.md, decisions/0022-team-vaults.md, index.md.

## [2026-11-30] decision | ADR 0022: the first `events` poll of a run takes the cursor only
The end-to-end test against Hangar's real channel showed that `events` with `cursor: null` holds its whole wait and swallows a `team-changed` of that time (in neither the answer nor the cursor). The poll of `link.rs` now starts each run (start, idle time, `reset`, failed poll) with `waitMs: 0` for the cursor, before the sessions are read, and long-polls only with a cursor; the fake Hangar of the tests behaves like Hangar's. [[0022-team-vaults]], "Events", says so. Pages changed: decisions/0022-team-vaults.md.

## [2026-11-30] decision | Search excerpts without control characters
[[0021-solo-vaults]], "Search and colors", states that every search excerpt, of private and shared notes alike, leaves out control and invisible characters (direction marks, ESC) but keeps the joiners, and is cut with the wiped lower case copy (`notes::excerpt_in`); a team hit has an empty excerpt. Pages changed: decisions/0021-solo-vaults.md.

## [2026-11-30] decision | ADR 0022: a failed poll tells the team area once
[[0022-team-vaults]], "Events", gains "Amendment 2026-11-30, a failed poll": a failure of the `events` poll other than `NotRunning` and `NotProven` drops the cursor and marks it dropped, so the first good read of the same run tells `team_changed` once and a `team-changed` of the failing moment is not lost; no flood, at most one notice after any number of failures, the 5 s failure pause stays. Pages changed: decisions/0022-team-vaults.md.

## [2026-11-30] decision | ADR 0022: a Hangar away for a moment counts as a failed poll too
[[0022-team-vaults]], "Amendment 2026-11-30, a failed poll", now covers every failure: also `NotRunning` and `NotProven` below `GONE_AFTER` (the same run away for one poll) mark the cursor dropped, so the first good read after it tells `team_changed` once; a Hangar gone keeps its rule of two failed polls. Test `a_moment_without_hangar_tells_the_team_area_once`. Pages changed: decisions/0022-team-vaults.md.

## [2026-11-30] decision | Shared notes on the desktop and sent to Hangar
[[0021-solo-vaults]] gains "Sticky notes and sending": a shared note, solo or team, sits on the desktop in a window `shared-note-<n>` whose note the backend's `Desk` keeps (folder only there), with its own capability `shared-note`; place and look in `meta.json` under `shared-<vault>`; at the start such a note stays closed and comes back once its vault opens in this run; a vault that does not open shows one calm line, typed text is never dropped; a copy moves the window onto it; page and sticky note send the saved text through `HangarLink::send`. [[0022-team-vaults]] gains the team's part: Hangar's old-key question before a send (`old-key` from the backend until confirmed), and shared sticky notes follow `team-changed`; its consequence about the missing question is resolved. Pages changed: decisions/0021-solo-vaults.md, decisions/0022-team-vaults.md, index.md.

## [2026-11-30] decision | ADR 0021: a slow git is `git`, not "no repository"
`git::common_dir` turned a timeout into `None`, so on a slow computer `shared_status` answered `unavailable` and the "Shared" group vanished, a task worktree could fall back to being its own project (and be remembered so), and the lock answered `lock-unavailable`. It now returns `Result<Option<_>, GitError>`: locating fails with `git` (window: `sharedNotes.errorGit`, "Try again"), the main worktree check propagates the error instead of falling back, and the lock stays fail closed but answers `git`. A save that fails with `git` or `busy` is now tried again by itself (1, 2, 4, 8, 16 s, then every 30 s) and says the text stays (`sharedNotes.errorGitSave`, `sharedNotes.errorBusySave`). [[0021-solo-vaults]], "Writing next to Hangar" and "Commands", say so. Tests `a_slow_git_while_locating_is_an_error_not_a_missing_repository`, `a_slow_git_for_the_main_worktree_is_an_error_not_a_fallback`, `a_slow_git_for_the_lock_writes_nothing_and_says_git`. Pages changed: decisions/0021-solo-vaults.md.

## [2026-11-30] decision | ADR 0023: earlier versions of shared notes
Filed [[0023-earlier-versions-of-shared-notes]]: shared notes, solo and team, keep earlier versions as the sealed files a save replaced (never plaintext), in the private notes' history tree under `shared-<vault id>`, by the rules of [[0019-earlier-versions]]; a solo version opens with the ring of this run only, a team version through `team/open` followed by the file now (Hangar's ledger keeps one digest per note); a team version under an unknown old key is shown, never restored; restoring is a save against the version read. [[0021-solo-vaults]], "Consequences", and [[0019-earlier-versions]], "Privacy", point to it. Pages changed: decisions/0023-earlier-versions-of-shared-notes.md (new), decisions/0021-solo-vaults.md, decisions/0019-earlier-versions.md, index.md.
Amended the same day: the ledger assumption is confirmed by Hangar's `seen.rs` (Hangar `main` at `47c610e`, its unit tests), including the `not-seen` window between the two `team/open` calls, which `reseal_known` skips and restoring avoids by a `write` seal; the open question in "Consequences" is now a note with that evidence.
Amended again the same day after the security review: restoring checks the file now against the version read before any `team/open` (N1) and refuses a version text over a note's size (I2); the settings' hint names the 60 days of deleted shared notes' versions (N2); an older build's "Delete all" leaves shared versions (I1).

## [2026-11-30] update | README screenshots for 0.4.0
[[release-process]] lists the ten README scenes of 0.4.0: the hero, then shared project notes, earlier versions, quick search, open tasks, links, Send to Hangar, sticky note, Paper look and categories. `tasks`, `links`, `search`, `versions`, `to-hangar` and `shared-open` (file `hangar-note-shared`) left the check scenes; `drive`, `settings` and `projects` became check scenes, their images left `docs/images`. The check scene `shared-team-page` clicked the color button that came with the shared notes' colors and timed out; it now picks the menu button by `aria-expanded`, as the versions scenes do. Pages changed: syntheses/release-process.md.

## [2026-11-30] decision | ADR 0022: the Team level as the overview of the team notes
[[0022-team-vaults]] gains "Team level (amendment 2026-11-30)": the "Team" level, a placeholder until now, asks every project of the sidebar with the new read-only command `shared_team_overview`, at most 3 at once, keeps the answers in the model and shows the projects whose notes are a team's, each with the rows or the calm line of its "Shared" group; a click opens the note on its project's page the way a search hit does. States `loading`, `empty`, `folders`; no new note on the level. `shared_status` is not used for it because a status does more than answer: it brings sticky notes back onto the desktop, resolves and stages Git conflicts, reseals old-key and absorbed notes, enters the watch list and the search, and asks the keychain for a solo vault. The overview reads `vault.json` first with the same checks; anything but a team vault answers `notTeam` without keychain or Hangar and costs only the git calls of locating the folder, once per run; a team vault asks `team/status` and `team/open` only (the interest and the seen ledger's learning named) and shares the located project and the scan cache with the status, so a later status finds the same verdicts and still does its work. `shared_team_level` keeps the `events` poll running while the level shows a team's folder. Pages changed: decisions/0022-team-vaults.md, index.md.

## [2026-12-01] decision | ADR 0022: Team level after the security review
[[0022-team-vaults]], "Team level": the link hands the notes area and the shared sticky notes to `TeamClient::wanted` apart, so the level's flag keeps the `events` poll only while the notes area is shown and a sticky note only with its own fresh question (N1); the scan cache keeps no title for a note whose own one is refused, only the mark, so the window's text for untitled notes reaches neither a later reader nor a copy's title (H1); a note records, from Hangar's source (commit `5170947`), that `team/open` learns into the seen ledger only while `scans_are_known` holds, never while `save` is `renewing` or `stale` (H3). Pages changed: decisions/0022-team-vaults.md.

## [2026-12-01] decision | ADR 0024: untick all, links to this note, code blocks
Filed [[0024-checklist-reset-backlinks-code-blocks]]: "Untick all" in the note menus as one undo step (`tickedMarkOffsets`, `isolateHistory`), offered only with a ticked task; "Links to this note" under the open note through the new hub-only command `note_backlinks`, which applies the resolving rule of [[0016-open-tasks-and-links]] (`links::links_to`) to link targets cached per file state (`NotesStore::scan_stamped`, `watch::state_of`); syntax colors in fenced blocks through `@codemirror/language-data` with inks mixed from the tokens (`src/codeColors.ts`, contrast measured in `codeColors.test.ts`) and a copy button per block in the editor (`EditorView.blockWrappers`) and the preview. Bundle measured with `pnpm build`: notes area at start 1060.7 to 1097.1 kB (gzip 340.8 to 354.4 kB). Checked in the README harness, check scenes `backlinks` and `code`. Pages changed: decisions/0024-checklist-reset-backlinks-code-blocks.md (new), index.md.

## [2026-12-01] decision | ADR 0024: hidden characters, places of links, long lines
[[0024-checklist-reset-backlinks-code-blocks]], "Code blocks": the editor marks controls, zero width characters and direction marks (`highlightSpecialChars` plus U+202A to U+202C and U+2068) and the preview marks the same set in fenced blocks with an isolated span around the character, so the exact copy holds nothing out of sight; the joiners U+200C and U+200D stay unmarked for emoji and scripts. "Links to this note" names the project or level of a note from another scope (`backlinkPlaces`). `lineLinks` in `src/links.ts` is linear (78 s before for a 1 MiB line of code spans and links in Vitest, milliseconds after), checked against the plain rules on 3000 seeded lines. Harness scene `code` ends with the preview's copy button in focus. Pages changed: decisions/0024-checklist-reset-backlinks-code-blocks.md.

## [2026-12-01] decision | ADR 0024: the core's link scans and cache after security review M1
[[0024-checklist-reset-backlinks-code-blocks]], "Code blocks": the core's `links.rs` reads a line in one pass (`code_spans` with the next run of each length, a forward cursor over the spans, the last `]]` kept, `each_link` with a visitor that can stop), checked against the former scans on every line of up to 10 characters; `link_targets` keeps at most 1000 different targets per note; the service's `LinkCache` holds at most 8 MiB and its mutex only for a lookup or a keep. Consequences amended with both limits. Pages changed: decisions/0024-checklist-reset-backlinks-code-blocks.md.

## [2026-12-01] decision | ADR 0024: hidden characters and backlinks after the low findings
[[0024-checklist-reset-backlinks-code-blocks]]: "Links to this note" are asked 200 ms after another note opens (`BACKLINKS_DELAY_MS`), a further switch cancels the question, so holding an arrow key in the list no longer scans 20 to 30 times a second. Editor and preview also mark U+2060 to U+2064, U+180E, the Hangul fillers (U+115F, U+1160, U+3164, U+FFA0) and the tag characters U+E0000 to U+E007F (ASCII smuggling against agent CLIs); a tag is one CodeMirror widget, named by its astral code point; variation selectors and the joiners stay unmarked, the three tag flag emoji show dots. The preview marks inline code as it marks fenced blocks (isolating `code` alone was rejected: the code itself would still read turned around); prose stays unmarked for Arabic and Hebrew. The preview's dot has an empty alternative text (`content: "\2022" / ""`), the span is `role="img"` with `aria-label`, as the editor's widget; `textContent` stays exact. Checked in headless Chromium. Pages changed: decisions/0024-checklist-reset-backlinks-code-blocks.md.

## [2026-12-01] decision | ADR 0024: scan reads and backlinks looks after the low findings
[[0024-checklist-reset-backlinks-code-blocks]], "Links to this note": search, open tasks and backlinks read a note through `notes::read_within` (a file above `MAX_NOTE_BYTES` answered from its opened length unread, every byte read counted against the budget, `ScanRead` tells `Unreadable` from `Skipped`); backlinks keep an unreadable note as linking nowhere per file state and never keep a skipped one; the latest look wins (`backlinks_generation`). The preview also marks indented code blocks; its dot keeps a plain `content` before the one with alternative text for older WebKit. Index line updated. Pages changed: decisions/0024-checklist-reset-backlinks-code-blocks.md, index.md.

## [2026-12-01] decision | ADR 0024: hidden characters after finding N1
[[0024-checklist-reset-backlinks-code-blocks]], "Hidden characters, second amendment": editor and preview also mark U+034F, U+17B4, U+17B5, U+180B to U+180D, U+180F, U+206A to U+206F, U+1BCA0 to U+1BCA3, U+1D173 to U+1D17A and the unassigned default ignorables U+2065, U+FFF0 to U+FFF8, U+E0080 to U+E00FF, U+E01F0 to U+E0FFF (finding L1, measured as zero width in headless Edge, [[default-ignorable-width-measurement]]) ("emoji smuggling" through the copy button). Tags, variation selectors and the joiners U+200C, U+200D are judged by where they stand in one pure function for both (`contextualHiddenChars`): a tag stays unmarked only inside the three fixed RGI flags (England, Scotland, Wales), never by tag grammar; a selector after another one, an ideographic one after no ideograph, and joiners in a run of two or more are marked. The editor draws them with a view plugin of its own, since CodeMirror's `MatchDecorator` reads a changed stretch without its neighbours; the preview judges code across its tags. Pages changed: decisions/0024-checklist-reset-backlinks-code-blocks.md, sources/default-ignorable-width-measurement.md (new, raw `raw/2026-12-01-default-ignorable-width-measurement.md`), index.md.

## [2026-12-02] decision | ADR 0025: template placeholders and search filters
[[0025-template-placeholders-and-search-filters]]: a template's draft fills `{{date}}`, `{{time}}` and `{{project}}` in the notes area (pure `fillPlaceholders`, ISO date and 24 hour time, nothing for the private notes, unknown names kept, the note's byte limit kept, a list of names as the place for `{{branch}}`); `color:`, `in:` and `open:` narrow the notes area's search and the quick search, read by one parser per layer with shared test cases (`src/searchFilters.cases.json`); the quick search gets the app's language and the own color names from the command, no new command or permission. Pages changed: decisions/0025-template-placeholders-and-search-filters.md (new), index.md.

## [2026-12-02] decision | ADR 0025: shared notes in the filters
[[0025-template-placeholders-and-search-filters]], after the acceptance review: a shared hit carries `onDesktop` from its look, so a shared sticky note passes `open:` in both searches; filters without a text in the notes area also show the open project's shared notes the window has listed (`hitsOfRows`), no new command. Pages changed: decisions/0025-template-placeholders-and-search-filters.md, index.md.

## [2026-12-03] decision | ADR 0026: third-party notices
[[0026-third-party-notices]]: `THIRD_PARTY_NOTICES.md` generated by `tools/third_party_notices.py` (cargo-about 0.9.3 offline for 302 Rust crates of the Windows build, pnpm for 62 production npm packages), checked against both lock files offline (`--check-locks`, unit test and CI step), installed as a bundle resource and shown under Help > "Third-party licenses" through the hub-only command `third_party_notices`. Found: MIT, Unicode-3.0, Apache-2.0, BSD-3-Clause, MPL-2.0 (five crates, source addresses listed), ISC, BSL-1.0, Zlib, BSD-2-Clause and PSF-2.0 (npm); all Rust licenses within `deny.toml`'s allow list. Pages changed: decisions/0026-third-party-notices.md (new), index.md.

## [2026-12-03] decision | ADR 0026: own license files and copyright lines after the acceptance review
[[0026-third-party-notices]]: where cargo-about has only a license's standard text, the crate's own license file that reads as that license is used (the windows-rs crates' `license-mit` with "Copyright (c) Microsoft Corporation.", the tauri plugins, minisign-verify), and for a plain `OR` the accepted alternative whose file the crate ships (brotli-decompressor under BSD-3-Clause, dunce under CC0-1.0); the standard text stays only for webview2-com, webview2-com-macros, webview2-com-sys, alloc-stdlib and clipboard-win. Copyright lines without a year ("Copyright Mathias Bynens") count. Packages without copyright line or author: 9 (was 25); file 397,309 bytes. The decision also names the release script's offline check (`notices_problem`) and the refusal of linked package files. Pages changed: decisions/0026-third-party-notices.md.

## [2026-12-03] decision | ADR 0026: jumps to the license texts, license files read again
[[0026-third-party-notices]]: in the dialog each reference to a license text whose anchor names a heading of the text becomes a button that scrolls there and focuses the heading (`linkAnchors`, `followReference` in `src/licenses.ts`; nothing navigates, other links stay text); both `anchor()` rules are checked against `tools/third_party_notices_anchors.json`. The generator reads every license file cargo-about names again (`license_file_text`: in Cargo's registry, a regular file, exactly the reported text); the generated file is unchanged. Pages changed: decisions/0026-third-party-notices.md.

## [2026-12-03] decision | ADR 0027: one note per Git branch
[[0027-branch-note]]: the notes area opens the note of the branch a project folder has checked out, or starts it titled with the branch; the branch is read from git's files in the core without a process, under the untrusted folder rules (caps, no links, local `gitdir:` only), worktrees share notes by the common folder's key, records in `marks.json` with the title as fallback, three hub-only commands, `{{branch}}` filled in templates; tray, jump list, CLI and a `branch:` filter left out with reasons. Pages changed: decisions/0027-branch-note.md (new), index.md.

## [2026-12-03] decision | ADR 0027: security review and acceptance findings
[[0027-branch-note]]: the branch commands read only at "This project" or a project the notes folder knows (`shared::project_folder` on `shared::folder_of`, `settings::valid_project`) and run on a blocking thread; the window reads the branch one at a time and at most once a second (`gatedRead`); project folder and `gitdir:` target checked as local by text and once resolved (`vault::git::really_remote`, shared with `check_folder`), drive-relative `gitdir:` refused; a worktree shares the repository's key only when its git folder is `<common>/worktrees/<name>` and names its `.git` file back, any other `.git` file is keyed by its own path (submodules keep a stable key of their own); a drive root's `.git` counts only for the root itself; `{{branch}}` takes the backend's title and drops direction and invisible characters; at the least list width the empty search rests as its magnifier. Pages changed: decisions/0027-branch-note.md.

## [2026-12-03] decision | ADR 0028: sticky notes shown only with their project
[[0028-project-sticky]]: a private project sticky note can show only while Hangar's active session works in its project (inside the project's folder, or the same place in a worktree of the same repository by ADR 0027's confirmed key); the link's poll also runs while such a note exists and reads the sessions after each `sessions-changed`; `ProjectGate` keeps an explicit presence per window, applies a context after 300 ms and shows everything when Hangar gives no trustworthy answer; windows are hidden and shown without focus, never closed; two new commands, `set_note_project_only` (note) and `hidden_stickies` (hub); shared sticky notes left out with reasons. Pages changed: decisions/0028-project-sticky.md (new), index.md.

## [2026-12-03] decision | ADR 0028: focus, raced steps and the first read after the reviews
[[0028-project-sticky]]: a note with the keyboard focus is not hidden (`Presence::HidingDeferred`, `Focus`, `ProjectGate::focused` fed by the window's focus events, hidden once the focus stayed away for 300 ms); steps carry their entry's generation and are taken only while `ProjectGate::current` holds, checked again after the window call (security finding L1); the single read at the first note applies only while nothing is known (`propose_if_unknown`, finding L2) and only with a poll thread; the option shows only with Hangar installed or when on; the notes area's mark is the struck through desktop. Pages changed: decisions/0028-project-sticky.md.

## [2026-12-03] decision | ADR 0028: focus findings L3 and L4 of the security re-review
[[0028-project-sticky]]: the gate keeps every private sticky window's focus from its events
(`Focus::Here`, `Leaving(token)`, `Elsewhere`), so `track` no longer asks the window (L3); a loss
of a following note's focus is confirmed by `left` with its token after 300 ms, checked and moved
under one lock (L4); only the latest loss acts, and a window that follows nothing starts no wait.
Pages changed: decisions/0028-project-sticky.md.

## [2026-12-03] decision | ADR 0028: one wait per series of focus losses, the window asked
[[0028-project-sticky]]: only a loss while none waits starts a wait (`Loss::start`); the wait
reads the newest token after each sleep (`ProjectGate::loss`), so the latest loss still gets its
full 300 ms; before deciding it asks `is_focused` and keeps the focus through `still_here`, which
sets `Here` only while its loss is the latest. Pages changed: decisions/0028-project-sticky.md.

## [2026-12-03] ingest | Measurement: time of a Markdown import
Own measurement of `import::run` in a release build: one note at a time is quadratic, batches of
32 under one hold of the scope lock are linear. Pages changed: sources/import-timing-measurement.md
(new), raw/2026-12-03-import-timing.md (new).

## [2026-12-03] decision | ADR 0029: importing notes from a Markdown folder
[[0029-markdown-import]]: File > "Import notes" with the backend's own folder dialog and a token,
the folder only read and checked as local and plain in preview and run, front matter, title, link
and duplicate rules, no categories from folders, notes made in batches (`NotesStore::create_notes`),
Windows Sticky Notes out of scope. Pages changed: decisions/0029-markdown-import.md (new),
index.md.

## [2026-12-03] decision | ADR 0029: review fixes for the Markdown import
[[0029-markdown-import]]: losses counted in the preview (`trimmed_links`, `cleared_front_matter`);
`markdown_images` in one pass (M1) and the reading cancellable; files read only with one name and
below the chosen folder by their handle (L1); a 25 ms pause between batches after Hangar's lock
wait (L2); prepared imports dropped on close and after 10 minutes (L3); cloud placeholders,
mapped drives, device names, the index limit, duplicates by hash, bidi isolation. Pages changed:
decisions/0029-markdown-import.md, index.md.

## [2026-12-03] decision | ADR 0029: the way out for cloud folders
[[0029-markdown-import]]: files left out as links or not downloaded, and a chosen folder refused
as not a folder or not downloaded, now name the way out (copy the folder outside the cloud folder
and import the copy); `showsCloudHint` in `src/importFlow.ts`. Pages changed:
decisions/0029-markdown-import.md.

## [2026-12-03] update | README screenshots for 0.5.0
pages/syntheses/release-process.md: the ten README scenes of 0.5.0 (new `links`, `code`, `branch`,
`import` and `search` scenes; `categories`, `tasks` and `versions` now check scenes, the earlier
`links`, `code`, `branch` and `search` kept as `link-suggestions`, `code-copy`, `branch-draft` and
`quick-search`), the images placed in the README's feature sections, why the Team level overview
stays out, and the `licenses` check scene timing out with smooth scrolling in headless Edge.

## [2026-12-03] decision | ADR 0014: Help > "Check for updates"
[[0014-updater]]: the app menu's Help group gets "Check for updates" where the build updates
itself; it opens the settings at the section on updates, focuses it and checks through the shared
`checkForUpdates` (`src/update.ts`), or only opens it while a check or an installation runs.
Pages changed: decisions/0014-updater.md, index.md.

## [2026-12-04] query | README screenshots for 0.6.0
The README's ten scenes were rendered again with `pnpm readme:shots` so that they show 0.6.0; the
scenes, their order and the README stay as for 0.5.0, since "Check for updates" in Help is no
feature to show in a screenshot. Pages changed: none (images only).

## [2026-12-06] decision | ADR 0030: owner-only folders on Linux and macOS
[[0030-owner-only-folders-on-unix]]: the start sets Hangar Note's own data folder and Hangar's existing
notes folders to 0700 on Unix so Hangar Drive backs up the notes path. Pages changed:
decisions/0030-owner-only-folders-on-unix.md, index.md.

## [2026-12-06] update | ADR 0030 after the security review
[[0030-owner-only-folders-on-unix]]: a development root and the real data folder of a start without
`HANGAR_NOTE_DATA_DIR` are left unchanged, `geteuid` decides the owner, a link found by `ENOTDIR` is
logged as a link. Pages changed: decisions/0030-owner-only-folders-on-unix.md, index.md.

## [2026-12-06] update | ADR 0006 checked against the real drive-local server
[[0006-sync-through-hangar-drive]]: the client matched Hangar Drive's real `hangar-drive-local`
server crate with its fake state in 9 tests (discovery, proof, status, folder request, item status,
events, worker across a restart); the app's own wiring is still missing. Pages changed:
decisions/0006-sync-through-hangar-drive.md.

## [2026-12-06] update | README for 0.7.0
README: the update offer names the _Update_ button at the top right, and the Hangar Drive entry says
that shared and team notes in a repository travel with Git. The ten scenes stay as they are; no
feature they show changed in 0.7.0. Pages changed: none.

## [2026-12-06] update | README video for 0.7
README: a poster image (`docs/images/hangar-note-video.jpg`) under the hero links to the 75 second
video of 0.7, uploaded as a file of the GitHub release v0.7.0 so the repository stays small. Pages
changed: none.

## [2026-12-06] update | README video removed again
Launch videos are shown only on the product website, so the poster and the link under the hero are
gone and the file was removed from the v0.7.0 release. Pages changed: none.

## [2026-12-18] lint | Residual risk of ADR 0005 and ADR 0021 checked against Hangar's code
[[0005-shared-notes-folder]] and [[0021-solo-vaults]] still read as if Hangar had not adopted the
contracts. Read in Hangar's repository (tags, `notes.rs`, `notes_lock.rs`, `project_notes.rs`,
`commands.rs`, `src/noteSaves.ts`; nothing changed or run): Hangar follows "notes-shared 1" since
0.18.0 and "shared-vault 1" since 0.19.0. Remaining risk named: a Hangar before those versions, and
the unchecked `NotesStore::write_note` (only caller `move_note`, negligible window; the daily review
does not call it). One gap fixed in Hangar's unreleased 0.23.0 (typing after focus left the panel).
Pages changed: decisions/0005-shared-notes-folder.md (Consequences, residual risk paragraph, new
amendment 2026-12-18), decisions/0021-solo-vaults.md (Consequences), overview.md (open risks),
index.md.

## [2026-12-18] lint | Hangar closes the unchecked write_note gap
Hangar's commit `fa7d01a9` (unreleased) creates a moved private note with its text under one lock
and makes `NotesStore::write_note` test only, read in its code. Pages changed:
decisions/0005-shared-notes-folder.md (residual risk, amendment 2026-12-18), overview.md (open risks).

## [2026-12-18] ingest | A team vault does not go back to solo
Hangar Note opened a team vault rewritten to solo with the same id with the solo ring left in the
keychain. Read in Hangar's code (`project_notes.rs`, `project_notes/team.rs`) and its ADR 0006
(amendment 2026-12-09; nothing changed or run there): Hangar keeps its record in its own data
folder, not in a place both apps share. Hangar Note now writes a record in the same format in its
own data folder, reads Hangar's, and locks such a vault (`downgraded`). Hangar reports that its
unreleased main branch reads Hangar Note's record as well (not read in its code here). Pages changed:
decisions/0021-solo-vaults.md and decisions/0022-team-vaults.md (amendment "Back to solo"),
index.md.

## [2026-12-18] ingest | Importing notes from Windows Sticky Notes
ADR 0031 records the import of Sticky Notes' `plum.sqlite`: a copy of the database and its log is
read, never the original; defensive schema reading; plain text, colors from the theme, no times.
The size of rusqlite with the bundled SQLite was measured (raw/2026-12-18-rusqlite-binary-size.md).
The facts about the database come from public sources named in the ADR and were not re-read or
checked against a real file; they are marked unverified. Pages changed:
decisions/0031-sticky-notes-import.md (new), decisions/0029-markdown-import.md (amendment),
sources/rusqlite-binary-size.md (new), overview.md, index.md.

## [2026-12-18] lint | ADR 0031 hardened after the security review
The Sticky Notes copy is read only as an ordinary table, with SQLite's defensive settings and limits,
under an interrupt guard with a time limit; leftovers are removed at start. Pages changed:
decisions/0031-sticky-notes-import.md.

## [2026-12-18] ingest | Hangar Backup in the Hangar family
ADR 0013 gains an addendum: Hangar Backup is a third row in the settings with its product page only,
because it has no release and writes no `install.json`. Pages changed:
decisions/0013-hangar-family.md, index.md.

## [2026-12-18] lint | License of the sister logos corrected
The logos of Hangar and Hangar Backup are not under MIT: their `TRADEMARKS.md` keep name and logo with
the project. Pages changed: decisions/0013-hangar-family.md.

## [2026-12-19] lint | README screenshots for 0.8.0
The `import` scene shows the import from Windows Sticky Notes; the folder import stays as the check
scene `import-preview`. Pages changed: syntheses/release-process.md.

## [2026-12-20] decision | Docking and rolling up sticky notes
ADR 0034: notes dock to edges while dragged through `WM_MOVING`, and roll up to their title bar with a double click.
Pages changed: decisions/0034-snap-and-roll-up.md.

## [2026-12-20] ingest | The archive for finished notes
ADR 0032 records the archive of 0.9.0: the `archived` field of `marks.json`, what an archived note still does, the page and the menus, and what multi-select and `is:archived` will need. Pages changed: decisions/0032-archive.md, index.md.

## [2026-12-20] decision | Due dates for tasks
ADR 0036: a task's due date is `@YYYY-MM-DD` in its text (Obsidian's calendar emoji form read only), one rule in the core and the editor held together by shared test cases, suggestions after `@`, and "All open tasks" grouped by due date. Pages changed: decisions/0036-task-due-dates.md, index.md.

## [2026-12-20] ingest | Selecting several notes
ADR 0033 records the multi-selection of 0.9.0: keys and clicks, the bar and menus, one undo per action, partial failures, read only, the held reload instead of a bulk backend command, and the accessibility choices. Pages changed: decisions/0033-multi-selection.md, index.md.

## [2026-12-22] ingest | Selection checked in the harness
The check scenes `selection` and `selection-paper` show the marks and the bar; a card no longer shows its check mark twice. After review: actions and their Undo queue instead of being dropped, the Mac toggles with Cmd+Return (Cmd+Space is Spotlight), a drag onto a category that holds every note already says so. Pages changed: decisions/0033-multi-selection.md, index.md.

## [2026-12-20] schema | ADR 0025 addendum: category, pin, archive and task filters
The addendum of 0.9.0 adds `category:`, `is:pinned`, `is:archived` and `has:tasks` to both searches, with the cost of `has:tasks` (new hub command `notes_with_open_tasks`, search limits, cancelling) and the shared notes rule. Pages changed: decisions/0025-template-placeholders-and-search-filters.md, index.md.

## [2026-12-22] schema | ADR 0025: has:tasks in the search, filter suggestions
`has:tasks` with a text is decided inside the store's search (`search_notes(query, has_tasks)`), the channel's search no longer shares its cancel counter, and both search fields suggest filter words. Pages changed: decisions/0025-template-placeholders-and-search-filters.md.

## [2026-12-20] ingest | Linux x64 beta, first stage
New ADR 0035: X11 for both packages, CI job `linux-bundle`, `--linux` and `--complete` in the release script, AppImage-only updater with restart, tray host check, POSIX locale, global keys unreliable under Wayland (global-hotkey 0.8.0 read), note from the clipboard off on Linux. ADR 0012 gains an addendum. Pages changed:
decisions/0035-linux-release.md (new), decisions/0012-one-click-note.md (addendum), syntheses/release-process.md, index.md.

## [2026-12-20] lint | ADR 0035 after review
Rework of the Linux first stage: pinned AppImage tools in CI, package patterns with spaces, `--complete --windows-only` and a hash check of the draft before publishing, headSha and host-qualified repository for gh, AppImage-only updater guarded by the runtime mount, vars_os restart, tray host timeout and re-show, helper environments scrubbed, Linux crates in THIRD_PARTY_NOTICES.md, reworded settings texts. Pages changed: decisions/0035-linux-release.md, syntheses/release-process.md.

## [2026-12-22] lint | ADR 0035 after the manager and security review
Build provenance for the AppImage and the .deb (attestation in CI, `gh attestation verify` before signing), a fixed compiler version and library hashes in the bundle job, `HostWatch` moved to the core crate and a kept session bus connection, the unreliable shortcut text and list entry, a test for the manual update section. Clippy, fmt and tests of both crates pass on Ubuntu in WSL (scratch copy); the hand checks on a real desktop stay open. Pages changed: decisions/0035-linux-release.md.

## [2026-12-22] schema | ADR 0017: the empty quick search never waits for a scope lock
The notes changed last read through `NotesStore::recent_texts`, outside every lock and without syncing a scope, so a foreign scope lock no longer delays the list or saving (before: 2 s per row). Pages changed: decisions/0017-quick-search-and-clipboard-note.md, index.md.

## [2026-12-22] ingest | ADR 0037: print a note and save it as a PDF
Read how Tauri 2.12.7 and wry 0.57.4 print (`window.print()` on Windows and Linux, `plugin:webview|print` with `core:webview:allow-print` only on macOS) and WebView2's print dialog kinds; decided the print sheet with `@media print`, the sticky note's detour through the notes area (`print_sticky`) and Ctrl+P. Pages changed: decisions/0037-print-a-note.md (new), index.md.

## [2026-12-22] lint | README screenshots for 0.9.0
The README shows selection, open tasks by due date, a `has:tasks` search and the archive; code, branch and import became check scenes, their images left the README, and `SCENES` lists the README's scenes first in its order. The earlier states stay as the check scenes `selection-toast`, `tasks-tick` and `search-color`. Pages changed: syntheses/release-process.md.

## [2026-12-22] schema | ADR 0038: paste images into private notes
Decided where a pasted image is stored, which images are taken, how its address is read safely, and what an export, a template and an import do with it, including the limits after the security review. Pages changed: decisions/0038-images-in-notes.md (new), index.md.

## [2026-12-22] schema | ADR 0039 and 0040: free cards, simpler writing
Decided how cards lie freely in the Paper look and keep their places, and how writing and the sidebar become calmer (hidden marks, format bar, color dots, update button beside the name). Pages changed: decisions/0039-free-cards-in-paper.md (new), decisions/0040-simpler-writing.md (new), index.md.

## [2026-12-22] schema | ADR 0038: size of an image, scaling down on paste
Added how an image's width is noted in its link and changed at its corner, and how an image over the limits is scaled down in the window before it is stored, with the limits for its source. Pages changed: decisions/0038-images-in-notes.md, index.md.

## [2026-12-22] schema | ADR 0039: Fixed, Snap and Free
Added the choice of how the cards of the Paper look move, the rules of the grid (solid placed cards, blocks, keyboard steps) and where the choice is kept. Pages changed: decisions/0039-free-cards-in-paper.md, index.md.

## [2026-12-22] ingest | Windows: a second start during the start hung the app
Measured on the installed 0.10.0-258 (tauri-runtime-wry 2.12, WebView2): the main thread's stack showed a window being built inside another one, waiting for the web context's lock it held itself. Pages changed: sources/nested-window-hang.md (new), platforms/webview2-nested-windows.md (new), overview.md, index.md.

## [2026-12-22] schema | ADR 0041: more note colors and own ones
Added the decision on eight more fixed colors and colors of one's own. Pages changed: decisions/0041-more-and-own-colors.md (new), index.md.

## [2026-12-22] ingest | More note colors and own ones built (ADR 0041)
Recorded how 0.9.0 and Hangar treat unknown color values and the resulting storage format. Pages changed: decisions/0041-more-and-own-colors.md.

## [2026-12-22] lint | README screenshots for 0.10.0
Brought the list of README scenes to 0.10.0: images, format bar and colors are new, the search image shows the quick search, links and the filters moved to the user guide. Pages changed: syntheses/release-process.md.

## [2026-12-22] ingest | Fonts and text size of notes (ADR 0042)
Recorded the decision for shipped fonts and one text size, with what was built: steps, keys, storage, font list and file sizes. Pages changed: decisions/0042-note-fonts-and-text-size.md.

## [2026-12-24] schema | ADR 0043: sticky notes as tabs
Decided how several sticky notes share one window as tabs without giving a view access to other notes. Pages changed: decisions/0043-sticky-note-tabs.md (new), index.md.

## [2026-12-24] schema | ADR 0044: settings menu and lines per note
Decided how the settings are split into sections and what one, two and three lines of a note show in the list. Pages changed: decisions/0044-settings-menu-and-list-lines.md (new), index.md.

## [2026-12-24] schema | ADR 0045: color sets
Decided how Hangar's color sets and accents are taken over, how they are stored and which contrasts they keep. Pages changed: decisions/0045-color-sets.md (new), index.md.

## [2026-12-24] schema | ADR 0043: windows without a jump
Added when a sticky note's window is shown and how a change from outside is taken over. Pages changed: decisions/0043-sticky-note-tabs.md.

## [2026-12-24] schema | ADR 0047 and 0048: calculations and desktop sets
Decided how a sum in a note is read and shown, and how sets of sticky notes are saved and switched. Pages changed: decisions/0047-calculations-in-notes.md (new), decisions/0048-desk-sets.md (new), index.md.

## [2026-12-24] schema | ADR 0046: reminders and repeating tasks
Decided the words for time and repeat in a note, what ticking a repeating task writes and how reminders are shown. Pages changed: decisions/0046-reminders-and-repeating-tasks.md (new), index.md.

## [2026-12-24] schema | ADR 0049: local dictation
Decided how Hangar's dictation is taken over for a notes app with several windows, what happens when the note a dictation started in is gone, and what the build needs. Pages changed: decisions/0049-local-dictation.md (new), index.md.

## [2026-12-24] update | ADR 0049 after acceptance review
Untaken text counts as busy for 5 s; focus behavior on Windows read from tao and tauri-runtime-wry; sign-out loses a running dictation.

## [2026-12-24] ingest | Windows.Media.Ocr from an unpackaged program
Measured and read the documentation. Pages changed: sources/windows-ocr-measurement.md (new), index.md.

## [2026-12-24] schema | ADR 0051: text in images
Decided how image text is recognized, cached and searched. Pages changed: decisions/0051-text-in-images.md (new), index.md.

## [2026-12-24] schema | ADR 0051: security review follow-ups
The image reader is no sandbox, a reader that ran out of time gets a second try. Pages changed: decisions/0051-text-in-images.md.

## [2026-12-24] schema | ADR 0052: notes pinned to a program
Decided how a sticky note follows the program in front, and that the rule is the note's own, not a desktop set's. Pages changed: decisions/0052-pinned-to-a-program.md (new), decisions/0048-desk-sets.md, index.md.

## [2026-12-24] schema | ADR 0052: security review follow-ups
Unused program names are removed, and a watch that cannot start hides nothing. Pages changed: decisions/0052-pinned-to-a-program.md.

## [2026-12-24] schema | ADR 0050: a chat with an AI in the open note
Decided how the chat writes into a note without losing text, what may leave the computer and how Hangar's chat routes are used. Pages changed: decisions/0050-ai-chat-in-a-note.md (new), syntheses/local-channel.md, index.md.

## [2026-12-24] schema | ADR 0053: locked private notes
Decided how a private note is locked, what opens it and what happens to its plaintext copies; the Hello key's signature is still to be tested on real PCs. Pages changed: decisions/0053-locked-notes.md (new), index.md.

## [2026-12-24] schema | ADR 0053: security review follow-ups
Locking drops the key even when saving fails, the home vault and the newest states are remembered in the data folder, locked notes name their kind, the journal is written first, and "New code" waits for a real rotation; the text says what Hello does not protect without a TPM. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: second security review, first part
The right code opens the notes whatever became of `vault.json`, a stranger's code replaces nothing, standby waits 250 ms, no disk under the lock state's mutex, and what cannot be wiped is named. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: locking a note and removing the lock
Locked notes get a random ID, a mark per note stops new versions, and the page names what stays readable and what a returning file does. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: Windows parts
Hello, session watch, cover and clipboard are built but not connected; our own copy is recognized by a mark instead of the sequence number (measured), and WebView2's crash reports cannot be turned off through Tauri. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: third security review
Moves borrow the key instead of holding it, check and delete through one handle on Windows, take only recorded trash copies, keep versions while they are open and report plaintext without a journal; the limits of synced folders and of the journal are named. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: fourth security review
A new note under the ID of a locked one keeps what is its own, a lock wins against windows that are being uncovered, a cancelled Hello prompt blocks the next one until Windows has ended it, read-only files go on older drives too, and the limits of the clipboard after a crash are named. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: connected to the app
Commands, permissions per window, the start, the end of Windows and quitting are built; the interface is not. One vault is open at a time, and the notes lock at the certain end of Windows, not at the question before it. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: starting over
Whoever has lost both the code and Hello can set up a new place on request; the old one stays the home until that is finished and is read only afterwards. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: no printing of the code
The first version offers the recovery code to be copied, saved as a file or written down, not printed. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: fifth security review
Trash copies go only with the note's present text, repeated saves do not hold off the time limit, a move that waits for an old vault can be given up, a set-up that went through is recognized, sticky notes keep their place when Windows ends, and `flush` counts locked notes. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: giving up "remove lock", empty places
"Remove lock" in an old vault can be given up after the plain note was edited, and an empty unknown vault is hidden only once there is a home. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0053: a text belongs to the version it was typed into
Every answer with a locked note's text has a number that goes along with each text typed into it, a view survives a failed read, and an empty new note is discarded only while nobody wrote in it anywhere. Pages changed: decisions/0053-locked-notes.md.

## [2026-12-24] update | ADR 0001, ADR 0046: security audit of the app layer
The app writes its own quoted Run value for this user, only the notes area receives the whole settings, the installer embeds the WebView2 bootstrapper, and reminders name the lock screen. Pages changed: decisions/0001-foundation.md, decisions/0046-reminders-and-repeating-tasks.md.

## [2026-12-24] update | ADR 0001: bootstrapper check, file drops, drive status, Linux autostart
The release checks the cached WebView2 setup, no window has the file drop handler, drive-sync-changed carries nothing, and the unquoted Linux autostart entry is listed as work before a Linux release. Pages changed: decisions/0001-foundation.md.

## [2026-12-24] update | ADR 0021, 0019, 0005: security check of the core
Which vault belongs to a repository is remembered and another one opens only after a yes; an older note put back and the plain text a move leaves are named as residual risks; a clock that jumps removes no earlier versions; file names are limited in bytes and long existing ones are read. Pages changed: decisions/0021-solo-vaults.md, decisions/0019-earlier-versions.md, decisions/0005-shared-notes-folder.md.

## [2026-12-24] update | ADR 0021: follow-up of the security check
A yes to other shared notes replaces the earlier confirmation, the first vault is taken over only if it opens the notes beside it, and the window says who can read along before the yes. Pages changed: decisions/0021-solo-vaults.md, decisions/0012-one-click-note.md.

## [2026-12-25] update | release-process: README scenes of 0.11.0
The README shows ten scenes, new are locked, chat, tabs, themes and sums; tasks has times and a repeat; images, format-bar, colors and search are the guide's alone. Pages changed: syntheses/release-process.md, index.md.

## [2026-12-25] update | release-process: a fix push for a red CI run
The run of 0.11.0 failed on Linux and macOS on two lints Windows does not raise; `--push-main` pushes a fix without a release. Pages changed: syntheses/release-process.md.

## [2026-12-25] update | ADR 0051: a listed WebP decoder may not work
The Windows Server runner lists the WebP decoder but failed to read the test image; the test now asks a reference file first. Pages changed: decisions/0051-text-in-images.md, index.md.

## [2026-12-25] update | ADR 0053: the open area looks like the normal view
Unlocked, the area uses the columns, cards, note head and footer of the normal view; a strip with "Lock now" and a lock at every title say that the notes are locked. Pages changed: decisions/0053-locked-notes.md, index.md.

## [2026-12-25] ingest | ADR 0054: one local check for all platforms
`tools/check_all.py` runs the suite for Windows and Linux and the lints for macOS before a push. Pages changed: decisions/0054-local-check-for-all-platforms.md, index.md.

## [2026-12-25] ingest | ADR 0055: one command for an action on many notes
Actions on a selection run in calls of 50 notes with one write per file and show how far they are; measured before and after. Pages changed: decisions/0055-bulk-commands.md, decisions/0033-multi-selection.md, index.md.

## [2026-12-25] update | release-process: README scenes of 0.12.0
`locked` shows the notes unlocked in the normal view, `selection` moves into the README and `sums` is the guide's alone. Pages changed: syntheses/release-process.md.

## [2026-12-25] update | release-process: the frontend is built away from sync clients
A sync client renamed `dist/index.html` and `dist/assets` during the build of 0.12.0, so its program had no user interface. The release script now builds the frontend beside the finished releases and checks that the program carries every file. Pages changed: syntheses/release-process.md.

## [2026-12-25] ingest | ADR 0056: every model and its thinking levels in the chat
The chat reads `chat/catalog`, falls back to `chat/models` only for a Hangar without that route, sends a level only if the fresh list names it, and sets no time limit of its own for a run. Pages changed: decisions/0056-every-model-in-the-chat.md, decisions/0050-ai-chat-in-a-note.md, syntheses/local-channel.md, index.md.

## [2026-12-25] update | ADR 0056: a model that moved, and what "on this computer" says
A model whose destination changed is chosen anew, also after a restart; a consent is stored only once its start went out; the group says "Server on this computer" again. Pages changed: decisions/0056-every-model-in-the-chat.md, decisions/0050-ai-chat-in-a-note.md.

## [2026-12-25] ingest | ADR 0057: a calm note color, and line numbers on demand
An open note in the notes area wears its color on head and edge unless "Whole note" is chosen; line numbers are off there until they are switched on. Pages changed: decisions/0057-calm-note-color.md, syntheses/release-process.md, index.md.

## [2026-12-25] ingest | ADR 0058: find and replace in the open note
Own search instead of a package, the focus rule, whole characters as places, and what holds for locked notes. Pages changed: decisions/0058-find-and-replace-in-a-note.md, index.md.

## [2026-12-25] update | ADR 0056: a missing model comes back, a darker chat area
An unused consent goes with a failed save and with a reset; a model that a list leaves out for a moment is taken up again; the chat area is darker than the note. Pages changed: decisions/0056-every-model-in-the-chat.md.

## [2026-12-25] ingest | ADR 0059: find every command with Ctrl+K
One search over the commands the menus already have, who keeps Ctrl+K, and when the search closes. Pages changed: decisions/0059-command-palette.md, index.md.

## [2026-12-25] ingest | ADR 0060: tables and the "/" menu
How a table is drawn and edited in the source, what a paste into a cell does, and where "/" opens its menu. Pages changed: decisions/0060-tables-and-slash-menu.md, index.md.

## [2026-12-25] ingest | ADR 0061: groups, sorting and saved searches
How the note list is grouped and sorted, and where saved searches live and what they hold. Pages changed: decisions/0061-note-list-and-saved-searches.md, index.md.

## [2026-12-25] ingest | ADR 0062: "Today" and the calendar
What both views show, how a task moves to another day, and which version a tick or a move is written against. Pages changed: decisions/0062-today-and-calendar.md, index.md.

## [2026-12-25] ingest | ADR 0065 and 0066: files attached to notes, and a screen area as a note
Where attached files live, what opens and what is only shown, why shared and locked notes take none, and how the screen area is picked. Pages changed: decisions/0065-attached-files.md, decisions/0066-note-from-screen-area.md, index.md.

## [2026-12-25] ingest | ADR 0064: calm sticky notes and the introduction
When the tools of a sticky note show, what always stays in sight, and who sees the introduction. Pages changed: decisions/0064-calm-sticky-notes-and-introduction.md, index.md.

## [2026-12-26] ingest | ADR 0070: ask all notes
How passages are chosen, what is shown and agreed before sending, what earlier questions carry along, and what goes when a note is locked. Pages changed: decisions/0070-ask-all-notes.md, index.md.

## [2026-12-26] ingest | ADR 0063: reading width, focus mode, outline and folding
How wide a line is, what the focus mode hides and who gets Escape first, which headings count, and how hidden text is guarded. Pages changed: decisions/0063-reading-width-focus-outline.md, index.md.

## [2026-12-26] update | release-process: README scenes of 0.13.0
Two new scenes, `models` and `find-replace`; the overview no longer shows line numbers. Pages changed: syntheses/release-process.md.

## [2026-12-26] ingest | ADR 0067, 0068 and 0069: dates while typing, the inbox note and link previews
When a typed date is offered and when not, who may read the clipboard and how appended and typed text meet, and what a link preview shows. Pages changed: decisions/0067-date-while-typing.md, decisions/0068-inbox-note.md, decisions/0069-link-preview.md, index.md.

## [2026-12-26] ingest | ADR 0071 to 0074: side by side, snippets, clean-up and show again later
How several open notes keep their text apart, when a snippet is offered, what counts as an equal note, and how a note put away comes back. Pages changed: decisions/0071-notes-side-by-side.md, decisions/0072-text-snippets.md, decisions/0073-clean-up-page.md, decisions/0074-show-again-later.md, index.md.

## [2026-12-26] ingest | ADR 0075 to 0078: split and merge, link suggestions, task board, callouts
In which order notes are written so that text is never missing, which titles are suggested, how "in progress" stays plain Markdown, and which boxes are drawn. Pages changed: decisions/0075-split-and-merge.md, decisions/0076-link-suggestions.md, decisions/0077-task-board.md, decisions/0078-callouts.md, decisions/0053-locked-notes.md, index.md.

## [2026-12-26] ingest | ADR 0079 to 0081: symbols, pictures in the list, spacing
Where a symbol is kept, how untrusted images are drawn with limits, and how the spacing leaves "Normal" as it was. Pages changed: decisions/0079-symbol-per-note.md, decisions/0080-pictures-in-the-list.md, decisions/0081-spacing-of-list-and-sidebar.md, index.md.

## [2026-12-26] update | ADR 0003: tags and README images carry the build number
From 0.13.0 on releases are tagged `vX.Y.Z-B` (older tags stay and are still found), and the README images show the build number of the release they belong to; `tools/release.py --version` stops when they do not. Pages changed: decisions/0003-version-scheme.md, decisions/0014-updater.md, syntheses/release-process.md.

## [2026-12-26] update | release-process: README scenes and build number in the images, 0.13.0
Five new README scenes (`side-by-side`, `ask`, `task-board`, `calendar`, `files`), `tabs`, `tasks`, `themes` and `selection` only in the guide, symbols and small pictures in the list, and `--build` for the build number the images show. Pages changed: syntheses/release-process.md.
