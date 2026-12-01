---
title: "ADR 0024: Untick all, links to this note and code blocks"
type: decision
status: accepted
superseded_by:
tags: [notes, tasks, links, editor, preview, ui, i18n, dependencies]
sources: []
created: 2026-12-01
updated: 2026-12-01
---

# ADR 0024: Untick all, links to this note and code blocks

## Context
The owner ordered three functions on 2026-12-01:

1. **Reset a checklist:** "Untick all" in a note's "…" menu (notes area and sticky note), offered
   only while the note has a ticked task. Every `- [x]` and `* [x]` (indented too, `[X]` too)
   becomes `[ ]`, as one change Ctrl+Z takes back; fenced code stays untouched.
2. **Links to this note:** under the open note's text in the notes area, a quiet list of the notes
   whose `[[Title]]` names it, with the resolving rule of [[0016-open-tasks-and-links]]; a click
   opens one, nothing shows without any. Computed purely and efficiently: never all notes parsed
   again on every keystroke.
3. **Code blocks:** syntax colors for common languages in fenced blocks, each language loaded only
   when a block names it, colors from the tokens and readable in every look, light and dark; a
   small copy button at the top right of each block (editor of the notes area, sticky notes and
   the preview), shown on hover or focus, reachable by keyboard, saying "Copied" for a moment, that
   copies the content without the fence lines.

What holds already: the editor draws task boxes from the Markdown syntax tree and flips one box
per click (`flipTask` in `src/editor.ts`); the window's task rule is `TASK_LINE` in
`src/noteText.ts`, the same as the core's ([[0016-open-tasks-and-links]]). The notes area knows
every note's title (`note_titles`) but no other note's text; the core resolves links
(`links::resolve`) and reads every note's text for a rename (`NotesStore::scan_texts`). Text the
window copies goes through the backend (`copy_text`, `src/clipboard.ts`), since the web clipboard
failed in WebView2.

## Options

### Untick all

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| The window writes the unticked text through its saver | no editor change | the editor's undo history would not know it; Ctrl+Z could not bring the ticks back |
| Replace the whole document in the editor | one transaction | the cursor, the selection and the scroll position jump; a long note redraws |
| **One transaction of single-character changes at each ticked mark (chosen)** | one undo step (`isolateHistory`), the cursor stays, nothing else moves; the offsets come from a tested pure function | none worth naming |

### Where "links to this note" are computed

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| In the window from the excerpts of the list | no new command | an excerpt holds 16 KiB at most and not every scope's notes; links further down are missed |
| A full scan of every note on each request (as a rename does) | simple | up to 64 MiB read each time a note opens |
| **A core command with a cache of each note's link targets by file state (chosen)** | the rule of ADR 0016 in one place (`links::links_to`); a request lists the scopes and stats each file, and reads only the files changed since the last request | a small cache in memory; a change that keeps a file's modification time and length is not seen (practically never) |

### Code colors and languages

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A fixed set of languages imported directly | no new dependency | each one in the editor's bundle, loaded at every start |
| **`@codemirror/language-data` as `codeLanguages` of the Markdown mode (chosen)** | about 140 languages known by name and file extension, each parser its own chunk fetched the first time a block names it; the Markdown mode parses the block again once it is there | one more direct dependency; the descriptions (names, aliases, loaders) live in the editor chunk |
| Colors per theme as new hex tokens | exact hues | sixteen note backgrounds to keep at 4.5 : 1 by hand |
| **Each ink a token mixed with the note's text color (chosen)** | the hue of an existing token (`--accent`, `--ok`, `--error`, `--drive`), the contrast of the text; a test measures every ink on every note tone and app surface, light and dark | the colors are softer than in a code editor's theme, which suits a note |

### Copy button in the editor

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A floating button positioned by the mouse | no change to the editor's DOM | not reachable by keyboard; flickers while scrolling |
| **A block wrapper around each fenced block (`EditorView.blockWrappers`) with the button as a widget on its first line (chosen)** | hover and the cursor in the block can show it with plain CSS; the button is a real button outside the editable text (`contenteditable=false`), so Tab reaches it and Enter or Space presses it | the wrapper API is new in `@codemirror/view` (present in 6.43) |

## Decision

### Untick all
- **Pure** (`src/noteText.ts`): `tickedMarkOffsets(text)` names the offset of the `x` or `X` in every
  ticked box of a task line (`TASK_LINE`: any indentation, `-`, `*`, `+`, `1.` or `1)`) outside
  fenced code (``` and ~~~, closed by the same character at least as long), line endings kept;
  `untickAll(text)` applies them. Tests cover markers, depth, case, code, CRLF and boxes in the
  middle of a line.
- **Editor** (`NoteEditor.untickAll`): one transaction of single-character changes with
  `userEvent: "input.untick"` and `isolateHistory.of("full")`; answers how many were unticked, 0
  while read only.
- **Menus**: "Untick all" (`tasks.untickAll`) in the open note's "…" menu of the notes area (not
  for a note on the desktop, never while read only), in the sticky note's menu and in the shared
  notes' page and sticky note, each only while the note has a ticked task (read when the menu
  opens). The notes area says "All ticks removed." with "Undo", which undoes only while the text
  is still the unticked one; the sticky notes show the unticked boxes and take the focus back to
  the text. No shortcut: the menu keys reach the item.

### Links to this note
- **Core** (`links.rs`): `link_targets(text)` gives a note's targets normalized, each once, code
  skipped; `links_to(targets, from_scope, note, candidates)` is the rule of ADR 0016: one target is
  the note's title, and from `from_scope` it resolves to that note, not to another of the same
  title.
- **Store** (`NotesStore::scan_stamped`): every listed note with the state of its file
  (`watch::state_of`: modification time in nanoseconds and length) and a read that counts against
  the search's budget (5000 files, 64 MiB); `visit` reads only when it wants the text.
- **Service** (`NotesService::backlinks(folder, id)`): the listed note's title, then every other
  listed note whose cached targets contain it and, per scope, whose links resolve to it; a note
  whose file state changed is read anew, one gone leaves the cache. Newest first, at most 200. A
  note not listed (in the trash) has none.
- **Command** `note_backlinks(folder, id)`, the notes area only (`hub_only`, `allow-note-backlinks`
  in `capabilities/hub.json`), on a blocking thread. It answers `LinkTarget`s, the same fields as
  `note_titles`.
- **Window** (`useNotesArea.tsx`, `NoteParts.tsx`): asked when another note opens and with every
  list load (when the titles are read anew), never while typing; an answer for another note is
  never shown. Under the text (editor and preview) a `nav` "Links to this note" lists the titles as
  link buttons in the note's accent; a click opens the note as a followed link does
  (`openInLevel`). Nothing is drawn without any. A note on the desktop shows none here.
- **Shared notes** have no links today (their editors get no `links`, ADR 0016 covers the private
  notes only), so they get no list either.

### Code blocks
- **Languages**: `markdown({ base: markdownLanguage, codeLanguages: languages })` with
  `@codemirror/language-data`; a parser loads the first time a block's info string names it.
- **Colors** (`src/codeColors.ts`): keywords from `--accent` (90 %), strings `--ok` (75 %),
  numbers and constants `--error` (70 %), types and attributes `--drive` (80 %), each mixed with
  `--note-text` in sRGB; comments the note's muted tone in italics, function names bold. The block
  sits on 6 % of the note's text color. `codeColors.test.ts` measures each ink at 4.5 : 1 at least
  on the sixteen note tones and the app's `--bg`, `--panel` and `--panel-raised`, with and without
  the tint, and the muted tone on the tint.
- **Editor** (`codeBlockPlugin` in `src/editor.ts`): each fenced block in view gets a block wrapper
  `div.cm-code-block` (active while the cursor stands in it), its lines `cm-code-line` (monospaced),
  and, when the window passes `codeCopy`, a copy button as a widget on its first line. The button
  keeps the cursor and the focus where they are on a click, copies `fencedBody` of the block's
  lines (fence lines off, the opening fence's indentation off, a missing closing fence running to
  the end) through `copy_text`, and says "Copied" with a check for 1.5 s (`aria-label` and title
  too). It shows on hover, while the cursor is in the block, on keyboard focus and while it says
  "Copied". The notes area, the sticky note and both shared note editors pass it.
- **Preview** (`src/markdownPreview.ts`): with a label, each fenced block is wrapped in
  `div.md-code` with a `button.md-code-copy` (a fixed icon, the escaped label); the notes area's
  click handler copies the block's `code` text (its last line break off) and says "Copied" on the
  button for 1.5 s. The preview keeps plain code without colors.
- **Hidden characters** (`src/hiddenChars.ts`): the copy is exact, so a control, zero width
  character or direction mark in a block reaches the clipboard (a terminal, for example), and a
  direction override makes code read differently from what it does. The editor therefore runs
  CodeMirror's `highlightSpecialChars` everywhere, with U+202A to U+202C and U+2068 added (its own
  list lacks them), drawn as a dot in the ink of numbers with the tooltip `code.hiddenChar`
  ("Hidden character U+202E"). The preview marks the same set inside fenced blocks: a
  `span.md-hidden-char` around the character itself (the copy stays exact), a dot before it, and
  `unicode-bidi: isolate`, so an override cannot turn the code around. Tags are skipped whole, so
  an info string never gets markup. Prose in the preview stays unmarked: it has no copy button.
  The zero width joiner and non-joiner (U+200C, U+200D) stay unmarked on purpose: emoji
  sequences, Persian and the Indic scripts need them, and neither reorders text.
- **Links from elsewhere**: under "Links to this note" a note from another scope than the open
  note names its project or level after the title, small in the muted tone and not underlined
  (`backlinkPlaces` in `src/links.ts`), so two notes of one title stay apart.
- **Long lines**: `lineLinks` in `src/links.ts` checked each link against every code span of the
  line and searched each `[[` to the end again; a 1 MiB line of `` `a`[[x]] `` took 78 s in
  Vitest. It is linear now (runs of backticks listed once with the next run of their length, one
  forward pointer each for spans, `]]` and `[`), checked against the plain rules on 3000 seeded
  lines, and the four 1 MiB cases run in milliseconds.
- **Long lines and the link cache in the core** (security review M1): `links.rs` had the same
  quadratic scans for code spans and `]]`, reached through `note_backlinks` and a rename on every
  note of an untrusted folder. `code_spans` pairs each run of backticks with the next run of its
  length in one backward pass, `line_links` asks code spans through a forward cursor and finds a
  `]]` again only once the last one lies behind the opening, and `each_link` hands the links to a
  visitor that can stop. Tests compare them with the former scans on every line of up to 10
  characters of backticks, brackets and text, and read three hostile 1 MiB notes in one pass.
  `link_targets` keeps at most `MAX_TARGETS_PER_NOTE` (1000) different targets of a note, the
  first ones; links to further targets do not count for backlinks, a rename still rewrites them
  all. The service's `LinkCache` is bounded by `MAX_LINK_CACHE_BYTES` (8 MiB, counted from the
  keys, the file state and the targets); a note that does not fit is read again on the next look
  and never kept, and its mutex is held only to look up and to keep, never while a file is read.

### Texts
`tasks.untickAll`, `tasks.unticked`, `links.backlinks`, `code.copy`, `code.copied`,
`code.hiddenChar` in the twelve languages; the changelog of 0.5.0 has one entry per function.

## Consequences
- `@codemirror/language-data` 6.5.2 becomes a direct dependency: MIT, by the CodeMirror author,
  29 packages more in the lock file (the `@codemirror/lang-*` parsers and `legacy-modes`), all MIT.
  Measured with `pnpm build` on 2026-12-01: what the notes area loads at start grows from 1060.7 kB
  (340.8 kB gzip) to 1097.1 kB (354.4 kB gzip), a sticky note's from 885.2 kB to 919.7 kB
  (293.6 to 306.7 kB gzip); the bundle as a whole from 22 files and 1562 kB to 140 files and
  2623 kB, the difference being the parsers, each loaded only when a block names its language.
  Alternative considered: a handful of languages imported directly, each in the start bundle.
- Tab from the editor now stops at the copy buttons of the blocks in view before it leaves the
  text; Shift+Tab goes back.
- The link cache lives for the run and holds a few short strings per note, 8 MiB at most; a
  request still lists every scope and stats every file, bounded like a search. A note with more
  than 1000 different link targets is not found as a backlink of the targets past the first 1000.
- "Untick all" in the notes area writes through the editor and its saver, so a note changed
  meanwhile gives the usual conflict; on the desktop the sticky note is the only editor.
- To check by hand after installing a build: "Untick all" and Ctrl+Z in the notes area, a sticky
  note and a shared note; Tab to a copy button and Enter in WebView2; the copied text in another
  program; a language block loading its colors; links to this note after a link is typed in
  another note and saved.

## Evidence
- Owner request of 2026-12-01 (quoted in the context).
- Code: `src/noteText.ts` (`tickedMarkOffsets`, `untickAll`, `fencedBody`), `src/editor.ts`
  (`untickAll`, `codeBlockPlugin`, `CopyWidget`), `src/codeColors.ts`, `src/markdownPreview.ts`,
  `src/useNotesArea.tsx`, `src/NoteParts.tsx`, `src/NoteWindow.tsx`, `src/SharedNoteWindow.tsx`,
  `src/SharedPage.tsx`; `crates/hangar-note-core/src/links.rs` (`link_targets`, `links_to`),
  `notes.rs` (`scan_stamped`), `service.rs` (`backlinks`); `src-tauri/src/commands.rs`
  (`note_backlinks`), `capabilities/hub.json`.
- Tests: `noteText.test.ts`, `editor.test.ts` (one undo, read only, the copy button in happy-dom),
  `codeColors.test.ts`, `markdownPreview.test.ts`, `NotesArea.test.tsx`, `NoteWindow.test.tsx`,
  `links.test.ts` (places, long lines), `securityConfig.test.ts` (titles and backlinks hub only);
  core `links::tests`, `service::tests::backlinks_name_the_notes_that_link_here`.
- Checked on 2026-12-01 in the README harness (check scenes `backlinks` and `code`, headless Edge,
  1296 px, light and dark): the project's deploy steps with "Links to this note: Release checklist"
  under the text; a TypeScript block in its colors with the copy button focused by keyboard and
  saying "Copied".

  > [!question] Unverified
  > Not run in the real app (no app start during the work): the copy through `copy_text` in
  > WebView2, Tab into the button inside the editor in WebView2, and the time of a first
  > `note_backlinks` over a large real notes folder.
