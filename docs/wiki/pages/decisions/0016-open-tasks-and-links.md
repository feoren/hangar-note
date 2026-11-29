---
title: "ADR 0016: Open tasks at a glance and links between notes"
type: decision
status: accepted
superseded_by:
tags: [notes, tasks, links, editor, ui, i18n, security]
sources: []
created: 2026-11-29
updated: 2026-11-29
---

# ADR 0016: Open tasks at a glance and links between notes

## Context
The owner ordered two functions on 2026-11-29 ("bau alles ein"):

1. **All open tasks at a glance:** one view collects the unticked checkboxes of the notes, grouped
   by note; a click on a task's text opens the note at that place; ticking it there ticks it in the
   note, written the normal way with the version check, never blindly; a note changed meanwhile
   gives a calm conflict and a fresh list. The logic (finding tasks, ticking one line, robust
   against code blocks, indentation, `*`, `-`, `+`, `[x]` and `[X]`) lives in the core with tests;
   large note sets are bounded and never block the window.
2. **Links between notes:** `[[Title]]` links another note, a click opens it, a renamed note keeps
   its links, typing `[[` offers titles, a missing target is marked quietly and offers "Create
   note", ambiguous titles follow a fixed rule, and a link's text is only ever text.

What holds already: Hangar Note writes Hangar's private notes folder together with Hangar
(contract "notes-shared 1", [[0005-shared-notes-folder]]): every note write carries the version
the editor read (the SHA-256 of the content, checked under the scope lock), a note on the desktop
is written only by its sticky note (B2), and Hangar parses its index files strictly, so nothing of
Hangar Note's goes into them. The editor writes tasks as `- [ ] ` (`toggleLinePrefix` in
`src/noteText.ts`) and draws a box for every task line its parser knows (`TASK_LINE`: a list marker
`-`, `*`, `+` or a number with `.` or `)`, then `[ ]`, `[x]` or `[X]`, outside fenced code).

**Does Hangar know `[[...]]`?** No. Hangar's notes preview (`src/markdownPreview.ts` of the Hangar
repository, markdown-it with `html: false`) has no rule for it; `[[Title]]` without a reference
definition is plain text there, brackets included. Its editor (`src/markdownEditor.ts`) styles
nothing for it either (read on 2026-11-29). So the files stay plain Markdown that reads the same in
both apps; Hangar shows the link as the text it is.

## Options

### Which notes "open tasks" collects

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Always every scope | one answer | the "Private" level would show a project's tasks; slow on large sets every time |
| **The scopes the list shows (chosen)** | the same rule as the trash: "Private", a project, or "All notes" from the sidebar for everything; one mental model; the person narrows a large set by choosing a level | to see all, choose "All notes" first |

### Ticking from the list

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| The window reads, flips and writes (as a paper card does) | no new command | the logic would live in the window; the task asked for it in the core |
| **A core command `set_task_done` with the version the list read (chosen)** | read, check, change and write in one place with tests; `done` is set, never toggled, so a repeated call cannot undo itself | one more command |

### Keeping links when a note is renamed

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A stable ID in the link (`[[Title\|id]]`) | survives any rename without writes | unreadable in Hangar and in every other editor; the ID is local to this folder |
| Aliases of old titles in Hangar Note's own data | no writes to notes | the files keep the old title, so Hangar, a second PC (Hangar Drive) and any reader see a dead name; aliases pile up and clash with new notes |
| **Rewrite `[[old]]` to `[[new]]` in the notes that named the renamed note (chosen)** | the files stay self-describing for Hangar, Hangar Drive and people; the same as most Markdown note apps do | writes to other notes, so it must follow every write rule; a note that cannot be written keeps the old title |

### Following a link in the editor

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Ctrl+click (Cmd+click) only | a click always places the cursor | the owner asked for "one click opens it"; a modifier has to be learned |
| **One click on the title, as a live preview does, plus Ctrl+click and Alt+Enter (chosen, rework of 2026-11-29)** | one click, as asked; the text stays editable: not while the cursor stands in the link, never on a selection, the brackets are a place to click into it | a click on a link's title cannot place the cursor there; the brackets or the arrow keys do |

## Decision

### Open tasks
- **Core** (`crates/hangar-note-core/src/tasks.rs`): a task line is exactly the editor's
  (`TASK_LINE`): any indentation of spaces or tabs, a marker `-`, `*`, `+`, `1.` or `1)`, white space,
  `[ ]`, `[x]` or `[X]`, then white space or the end of the line. Lines inside fenced code blocks
  (```` ``` ```` or `~~~`, closed by a fence of the same character at least as long, an unclosed one
  running to the end) are never tasks. `open_tasks` lists the unticked ones with their 0-based line
  and their text (trimmed, at most 300 characters). `set_done(text, line, done)` sets that line's
  mark only; every other byte stays, CRLF included, and a task already in that state keeps its
  mark (`[X]` stays `[X]`); a line that is no task answers `None`.
- **Service** (`NotesService::open_tasks`): reads the notes of the asked scopes as the search reads
  them (`NotesStore::scan_texts`: outside the lock, at most 5000 files and 64 MiB, files over 1 MiB
  or not UTF-8 skipped) and answers `TaskNote`s (scope key, path, ID, title, the version of the
  text read, last change, color, on the desktop, tasks), newest note first; at most 1000 tasks and
  200 of one note, `cut` when more were left out. A scope whose index names a working folder of
  another key is left out (a window could not address its notes).
- **Ticking** (`NotesService::set_task_done(folder, id, line, done, expected)`): only while the notes
  can be written; reads the note and its version, answers `changed` when the version is not
  `expected` (the one the list read), `invalid` when the line is no task (`ServiceError::NotATask`),
  else writes the new text through `NotesService::write` as the notes area (`Editor::Hub`), with
  that version checked again under the scope lock: a note on the desktop is `on-desktop`, a change
  between the read and the write is `changed`. A note that cannot be read ends it with its error;
  nothing is ever written from a copy. The answer is the new version; the window sends it with the
  next tick of the same note.
- **Page** (`src/TasksPage.tsx`, state in `src/openTasks.ts`): "Open tasks" in the sidebar below
  "All notes", a place like the trash (Escape and "Back" return, the focus goes back to the entry).
  It names the shown scope ("In: Private"), groups by note with the note's color as the list's 3 px
  edge, the project beside it in "All notes" and the count of open tasks. A task's text (Markdown
  marks and link brackets taken off, shown as text) opens its note with the cursor after the box
  (`NoteEditor.revealLine`); the note's title opens it at its first task. The box ticks; a ticked
  task stays struck through until the list loads again, so a second click unticks it. Ticks run one
  after the other. `changed` shows "“Title” changed meanwhile, so the list is fresh again. Tick the
  task once more." as a quiet info and loads the list again; any other failure says why as a failed
  action does. A note on the desktop has its boxes disabled with "This note sits on the desktop:
  tick the task off there."; read only says so once. Changes from outside (`notes-changed`) load the
  list again. The note open in the notes area was saved when the page opened (`leaveFor`); a tick of
  it re-reads it (`refreshOpen`), so its next save carries the new version.
- **Not blocking**: the command runs on a blocking thread (`spawn_blocking`), the window awaits it;
  the editor and the list stay usable meanwhile.

### Links between notes
- **Syntax** (`links.rs` and `src/links.ts`, the same rules and test cases): `[[`, a target of 1 to
  200 characters without `[`, `]`, a line break, a control character, U+2028 or U+2029 and not blank,
  then `]]`. Inline code spans and fenced code hold no links. No alias syntax (`[[a|b]]` is a link
  to "a|b"): fewer rules, and `|` may stand in a title. A title with `[` or `]` cannot be linked.
- **Resolving**: targets compare trimmed and lowercased. Among the listed notes (never the trash):
  those in the linking note's own scope first, the newest of them by last change; else the newest of
  all scopes; equal times go to the smaller scope key, then the smaller ID. "Level" means the scope
  here: General is the "Private" level, a project folder the "Project" level.
- **Titles in the window**: `note_titles` answers every listed note as `LinkTarget` (scope key, path,
  ID, title, last change; nothing else, at most 20 000), read on a blocking thread; the notes area
  reads them with every list load and before following a link, so a note made a moment ago counts.
- **Editor** (`src/editor.ts`): a link shows in the note's accent with the pointer cursor and the
  tooltip "Open “Title”", its brackets quiet; a missing one muted and dotted, tooltip "No note
  “Title” yet". **One click on the title follows it** (`plainClickOpens` in `src/links.ts`, the
  decision as a pure function with tests): the left button, no Shift, Alt, Ctrl or Cmd, a single
  press, moved at most 4 px, nothing selected after it, on the title (not a bracket), and the cursor
  not standing in that link before the press (then the person is editing it, and the link shows
  the text cursor). The follow waits 250 ms, so the second press of a double click cancels it and
  selects a word as anywhere else. Before following, the selection from before the press comes
  back, but only while the selection is still the one the click placed (`restoreAfterFollow`):
  left in the link, the cursor would make the next click on it an edit, so a second click in a
  sticky note or on a missing link would do nothing. The release is read by an event observer,
  since the editor's own mouse selection marks it handled; the waiting follow ends with the editor.
  A link is followed the way that never drops text (`leave`, security review N1): a click on a link
  never counts as the second try of "leave anyway", so with a failing save the note stays open with
  its text and the warning with "Copy as Markdown". The brackets stay plain click targets; the arrow keys go into the
  link. Ctrl+click (Cmd+click) and Alt+Enter at the cursor follow it as well (`src/shortcuts.ts`:
  `isFollowClick`, `matchFollowLinkShortcut`; Ctrl+Enter is CodeMirror's "blank line below", and
  AltGr arrives as Ctrl+Alt, so neither is used). A missing link's click shows the notice with
  "Create note". The same rule holds in a sticky note.
  Typing `[[` offers up to eight titles (`@codemirror/autocomplete`, arrows, Enter, Escape; starts
  with the typed text first, then contains it; the own scope first, then the newest; each title
  once); a choice closes the link with `]]` unless they follow already.
- **Preview** (`src/markdownPreview.ts`): a link becomes a `span` with `role="link"`, `tabindex="0"`,
  the escaped title as text and in `data-note-link`; never an `a`, an address or a path. A plain
  click, Enter or Space follows it. The list's excerpt and the paper cards show a link as its title.
- **Following** (`useNotesArea.tsx`): the note opens in its level (the "All notes" list stays as it
  is), the open note saved first as for any switch. Without a note the one notice place says "There
  is no note “Title” yet." with "Create note": `create_linked_note` makes an empty note with that
  title in the linking note's folder, in the color of new notes, or answers one of that title made
  meanwhile there (`existed`), so a second click makes no second note and nothing is written over
  one. The note is kept even while empty: it is a link's target, made on purpose. Read only, or a
  title that cannot be linked, the notice comes without the button.
- **Sticky notes**: links are drawn alike, without "missing", since a sticky note learns nothing
  about other notes. Following one saves first and calls `follow_link(title)`; the backend takes the
  note's scope from the window's label (never from the window's word), checks the title as a note's,
  and hands `HubRequest::Link { folder, title }` to the notes area, which resolves it from that
  scope as above and opens the note or offers to create it. No autocomplete there. Each window
  follows a link at most every 250 ms (`requests::LinkGate`, security review N1): a call too soon
  is dropped, so a window calling in a loop cannot keep raising the notes area.
- **Rename** (`NotesService::rename_relinking`, only for a title the person chose in the notes
  area: `windows::relinks(label, by_person)`, security review; a sticky note's rename by the person
  goes through `NotesService::rename`, which ends the automatic title and never writes another
  note): before the rename the service takes the
  listed titles; after it, it reads every note as the search does and, for each note containing
  `[[`, checks whether `[[old]]` named the renamed note from that note's scope (the rule above, on
  the titles before the rename). Those links are rewritten to `[[new]]` (`links::relink`; code
  untouched, line endings kept) and each note is written through `NotesService::write` as the notes
  area with the version just read. A note changed meanwhile (`changed`), on the desktop (its sticky
  note is its only editor), or a new title that cannot stand in a link is left as it is and counted.
  The answer `Renamed { relinked, skipped }` reaches the window; the notes area says "Notes still
  linking to the old title: N. They changed meanwhile or sit on the desktop." when `skipped > 0`,
  or, when the new title cannot stand in a link, "The new title has square brackets, so N notes
  still point to the old title." The notes area saves the open note before the rename (and keeps
  the old title when that fails) and, when `relinked > 0`, reads it anew, text and version, while
  nothing typed waits (security review N2), so a link to itself is rewritten too and the next save
  after F2 is no needless conflict. Titles that follow the first line (automatic titles of new notes) change
  with every pause while typing; their links are not followed. A rename that only changes case or
  surrounding space rewrites nothing (the links still resolve).

### Commands and rights
| Command | Window | Why |
| --- | --- | --- |
| `open_tasks(folders)` | notes area | the page lives there |
| `set_task_done(folder, id, line, done, expected)` | notes area | the notes area is the editor of notes not on the desktop |
| `note_titles()` | notes area | marking, completing and following links |
| `create_linked_note(folder, title)` | notes area | "Create note" is offered there |
| `follow_link(title)` | sticky note | the one way a sticky note's link reaches the notes area; it carries only the title, the scope comes from the window |

`rename_note` keeps its rights and now answers `Renamed`; it runs on a blocking thread, and only
the notes area's call takes links along. The new
error variant `NotATask` reaches the window as `invalid`; no new code. Sticky notes get no title
list, no task command and no create command: following a link needs none of it.

### Texts and keys
- UI texts in the twelve languages: `tasks.*`, `links.*`, `key.enter`, `keys.followLink`; the keys
  dialog lists "Click or Alt+Enter: Open a linked note" (⌥↩ on macOS).
- Changelog 0.4.0: two entries (open tasks, links), twelve languages, at most 160 characters each.

## Consequences
- The files stay plain Markdown that Hangar shows as text; nothing new goes into Hangar's indexes
  or into Hangar Note's own data files.
- A rename writes other notes. They are written only the normal way, each against the version just
  read, never on the desktop and never while read only; what cannot be written keeps the old title
  and is counted, never forced. Residual risk: a link in a note on the desktop or one changed in the
  same moment keeps the old title and from then on reads as missing (marked, with "Create note").
- A rename reads up to 64 MiB of notes on a blocking thread; on very large sets it takes a moment
  without blocking any window. The limits of a search apply, so notes beyond them keep old links.
- Links resolve by title: two notes of the same title in one scope pick the newer one. Renaming one
  of them rewrites the links that named it by the rule, also those meant for the other; the rule is
  stated so it can be predicted.
- `@codemirror/autocomplete` becomes a direct dependency: MIT, by the CodeMirror author, already
  installed as a dependency of `@codemirror/lang-markdown` in the same version (6.20.4), so the
  lock file adds no package; it adds its code to the editor chunk. Alternative considered: an own
  popup with its own keyboard and ARIA handling, more code to keep accessible.
- To check by hand after installing a build: a tick in "Open tasks" while Hangar edits the same note
  (the calm conflict), a task of a note on the desktop, one click on a link (and not while the
  cursor stands in it, not on a drag or a double click), Ctrl+click and Alt+Enter on a link, `[[`
  completion with the keyboard, a link in a sticky note opening the notes area, "Create note", a
  rename with links in other notes and in a note on the desktop (the notice), and a large notes
  folder (the page stays responsive).

## Evidence
- Owner request of 2026-11-29 (quoted in the context).
- Hangar's `src/markdownPreview.ts` and `src/markdownEditor.ts` (Hangar repository, read on
  2026-11-29): no `[[` rule.
- Code: `crates/hangar-note-core/src/tasks.rs`, `links.rs`, `notes.rs` (`note_titles`,
  `scan_texts`, `listed_scopes`), `service.rs` (`open_tasks`, `set_task_done`, `note_titles`,
  `create_linked`, `rename`, `rename_relinking`, `relink`), `requests.rs` (`HubRequest::Link`,
  `LinkGate`); `src-tauri/src/windows.rs` (`relinks`); `src-tauri/src/commands.rs`,
  `capabilities/hub.json`, `capabilities/note.json`; `src/links.ts`, `src/openTasks.ts`,
  `src/TasksPage.tsx`, `src/editor.ts`, `src/markdownPreview.ts`, `src/noteText.ts`,
  `src/useNotesArea.tsx`, `src/NoteWindow.tsx`, `src/shortcuts.ts`, `src/KeysDialog.tsx`.
- Checked on 2026-11-29 in the README harness (`tools/readme-shots`, check scenes `tasks` and
  `links`, headless Edge): the page of open tasks in "All notes" at 1296 px and in the paper look at
  760 px, light and dark, one task ticked, a note on the desktop with its hint; a link to an existing
  note, a dotted missing one and the `[[` suggestions in the note's tones, English and German. The
  suggestion list stays open a second after typing.

  > [!question] Unverified
  > Not run in the real app (no app start during the work): the click rule, Ctrl+click and Alt+Enter
  > in WebView2,
  > `follow_link` from a sticky note, a rename against a running Hangar, and the time of a scan over
  > a large real notes folder.
