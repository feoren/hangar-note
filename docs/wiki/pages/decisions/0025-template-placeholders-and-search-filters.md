---
title: "ADR 0025: Template placeholders and search filters"
type: decision
status: accepted
superseded_by:
tags: [templates, search, quick-search, i18n, ui]
sources: []
created: 2026-12-02
updated: 2026-12-20
---

# ADR 0025: Template placeholders and search filters

## Context
Two additions for 0.5.0:

1. **Placeholders in templates.** A new note from a template fills `{{date}}`, `{{time}}` and
   `{{project}}`. `{{branch}}` follows later and needs a place to go, not code yet.
2. **Filters in both searches.** `color:<color>`, `in:<project or private>` and `open:` (the note
   lies on the desktop) in the notes area's search and in the quick search
   ([[0017-quick-search-and-clipboard-note]]).

What holds already:

- Templates ([[0015-pin-today-templates]]): the built-in ones are UI texts (`templates.*` in
  `i18n/<lang>.json`), the person's own come from `templates.json`. A note from a template is a
  draft of the notes area (`startDraft` in `src/useNotesArea.tsx`), made only once something is
  typed; its title follows its first line (`titleFromText`, at most `AUTO_TITLE_LENGTH` = 60
  characters, so within the title limit of 200 and the file stem of 80). The note of the day
  starts from the day plan when the setting says so; the tray, the jump list and
  `hangar-note today` reach the same `openToday` through the notes area. The quick note, a
  captured text, the clipboard note, the one-click note (`ui/new_note.rs`), the command line and
  the local channel never use a template.
- The notes area's search asks the backend for a text (`search_notes`, `shared_search`) and has
  the color and category chips of its own. The quick search sends its text to `quick_search`,
  whose core (`quick_search.rs`) merges the store's hits with the shared ones; its window learns
  no project list, no category and no color name (security review of ADR 0017).

## Options

### Where placeholders are filled

| Where | Advantage | Disadvantage |
| --- | --- | --- |
| A pure function in the core, a new command | one place for every path | every template path is in the window; a new IPC command and a round trip before the draft shows; the local time in Rust is Windows only (`capture.rs`) |
| **A pure function in `src/templates.ts`** | every path already passes it (menu, note of the day); no IPC; the window's clock is the local one | a later backend path would need a twin |

### Format of `{{date}}` and `{{time}}`

| Format | Advantage | Disadvantage |
| --- | --- | --- |
| **ISO `YYYY-MM-DD`, `HH:MM` (24 h)** | the same in every language, sortable, the note of the day's key (`localDay`) | not the long date of the note of the day's title |
| The app language's long date | reads naturally | a template written once mixes languages; changes with the language; long titles |

### What `{{project}}` gives in the private notes

| Value | Advantage | Disadvantage |
| --- | --- | --- |
| **Nothing** | "Private" is a level, not a project; nothing in the app's language stays in the note | `Project: {{project}}` leaves `Project: ` |
| "Private" in the app's language | never empty | a word of one language, fixed in the note |

### Where the filter words are read

The notes area's search runs in its window, the quick search's in the core. Parsing the words in
the quick search window would need the project names there (it learns none), so each layer reads
them itself; one file of test cases (`src/searchFilters.cases.json`) is read by both test suites,
so the rules cannot drift.

### Which filters

`color:`, `in:`, `open:` as ordered. `tag:` was weighed and left out: notes have no tags, the
categories already have one-click chips in the notes area, and the quick search window
deliberately carries no categories.

## Decision

### Placeholders
- `fillPlaceholders(text, values, maxBytes)` and `placeholderValues(now, project)` in
  `src/templates.ts`, pure and tested; `useNotesArea.tsx` calls them for "New note from template"
  and for the note of the day's day plan, as the draft starts.
- Only the exact spellings `{{date}}`, `{{time}}` and `{{project}}` are filled, in one pass, so a
  value holding `{{time}}` stays as it is. Unknown names (`{{weather}}`, today also `{{branch}}`)
  and other spellings (`{{ date }}`, `{{Date}}`) stay as written; that is the escape: no other rule
  is needed.
- `{{date}}` is the local day as `YYYY-MM-DD`, `{{time}}` the local time as `HH:MM`;
  `{{project}}` the project's name as the sidebar shows it (`projectPlaceholder`, the last part of
  the folder), nothing for the private notes of no project. The path comes from an untrusted
  `folder.json`, so control characters, line breaks, U+2028 and U+2029 in the name become spaces
  (the characters `cleanTitle` refuses, `isTitleControl`) and a name longer than 80 characters is
  cut with an ellipsis, as a quick search row cuts it (`MAX_PROJECT_CHARS`).
- Filled in the text; the title follows the first line, so the title gets the filled values and
  keeps its limits. A value that would make the text longer than `MAX_NOTE_BYTES` (1 MiB, UTF-8)
  is left out and its placeholder stays (a 64 KiB template of `{{project}}` with a long folder name
  could otherwise pass the limit).
- Extension point: a further placeholder is a name in `PLACEHOLDER_NAMES` and a value in
  `placeholderValues`; the type makes both necessary.
- The settings' template section explains them in one quiet line (`templates.placeholdersHint`).

### Search filters
- `src/searchFilters.ts` (notes area) and `crates/hangar-note-core/src/search_filters.rs` (quick
  search): `parseSearch` / `parse_search` split the words at white space and read
  `color:<value>`, `in:<value>` and `open:`; the keys in any case, always English.
- `color:` takes a color's key, its name in the app's language and the person's own color name
  (`colorNames` in `settings.json`), compared without case; a value naming two colors (an own name
  equal to another color's name) means either.
- `in:` takes the start of "private" or of the private level's name in the app's language, and
  the start of a project's name the notes folder knows (`list_folders` in the core, the sidebar's
  folders in the window). The core lists the folders only when a word starts with `in:` in any
  case (`names_a_place`), not at every keystroke. A row passes by its project's name starting
  with the value, so a project with shared notes only passes too once the word is a filter.
- `open:` takes nothing after the colon. A shared note passes it while it lies on the desktop as a
  shared sticky note: a shared hit carries `onDesktop` from its look in `meta.json`
  (`vault::search`, as `vault/looks.rs` lists it), and the quick search's row takes it over. A
  shared note never passes `in:private`.
- Several words of one kind mean either; different kinds must all hold.
- A word that is incomplete (`color:`, `in:`) or names nothing known (`color:teal`, `in:nowhere`,
  `open:yes`, `tag:x`) is text. Without any filter the query is searched exactly as typed;
  with filters, the remaining words joined by one space.
- With a text, the backend searches the text only (private and shared), and the hits are
  filtered. Filters alone list what they match among the private notes: in the notes area every
  note of "All notes" (`list_notes`), in the quick search the notes changed last. The notes area
  adds the shared notes it has listed already, those of the open project on the "Project" level
  (`hitsOfRows`, no excerpt), filtered alike; no command is asked for them. The quick search shows
  no shared notes for filters alone, as an empty quick search shows none either.
- The quick search's language is the language of `settings.json`, else the system's UI language
  (`tray::settings_language`, as the provisional title), else English; the command passes it with
  the own color names to the core (`SearchWords`). No new command, no new permission; the window
  still sends only its text and learns nothing more.
- The notes area's search field takes at most `MAX_SEARCH_CHARS` (200) characters, as the quick
  search's does, the store's limit for a search.
- A tooltip on both search fields names the filters (`search.filtersTip`); its words are real
  filters in every language (tested in both layers). "Nothing found" with filters says "matches",
  not "contains" (`notes.noFilterHits`).

## Consequences
- A project with shared notes only is not in the vocabulary: `in:<its name>` is text there. Its
  rows still pass any `in:` word that is a filter and names their start.
- Project names with spaces are reached by their start (`in:my` for "my project"); no quoting.
- An own color name of several words is reached through the color's key or built-in name.
- The text with filters loses repeated spaces between its words; the store's search is a plain
  substring search, so `a  b` and `a b` differ only there.
- `{{branch}}` comes with its value in a later package; until then it stays as written.

## Evidence
- Tests: `src/templates.test.ts` (filling, one pass, limits, area names),
  `src/searchFilters.test.ts` and `search_filters.rs` (the shared cases, the vocabulary of a
  language, the tooltip in all twelve languages), `quick_search.rs`
  (`filter_words_narrow_the_hits`, a shared sticky note passing `open:`),
  `vault/search_tests.rs` (`a_hit_knows_whether_its_note_is_on_the_desktop`),
  `src/sharedNotes.test.ts` (`onDesktop` parsed, `hitsOfRows`), `src/NotesArea.test.tsx` (a
  template's draft, filters with and without a text, shared notes for `open:` and for filters
  alone), `src/TemplatesSection.test.tsx` (the hint).

## Addendum 2026-12-20: category, pin, archive and task filters (0.9.0)

Four more words in both searches, read by the same two parsers and the same shared cases
(`src/searchFilters.cases.json`). [[0032-archive]] prepared `is:archived`; this builds it.

### Decision
- `category:<start>`: the start of the name of one of the person's categories, compared without
  case and trimmed, `category:work` finds "Work stuff". Like `in:`, a word is one run of
  non-blank characters, so a name with a space is reached by its start (`category:home` for
  "Home office"), no quoting. The parser turns the word into the IDs of the categories it names
  (`SearchFilters.categories`, sorted, without repeats); a note passes when it is in any of them.
  Several `category:` words mean either, as several colors do; other kinds must all hold. A word
  that names no category (`category:`, `category:nowhere`, a middle of a name) is text. The
  vocabulary carries the categories (`SearchVocabulary.categories`): the notes area from its
  loaded list, the quick search from `CategoryStore::list` in memory, so no folder is read for it.
  A quick search row still carries no category: the filter reads them in the core only.
- `is:pinned` and `is:archived`: no more words after `is:`; every other value (`is:`, `is:done`)
  is text. Both may stand together and both must hold. In the notes area a row says it already
  (`pinned`, `archived`); in the quick search the filter reads the pin from `marks.json` in the
  core and a row still says only `archived` (ADR 0032).
- `is:archived` lists only archived notes: the filters alone list the archive beside the list, as
  they did (`listArchive` with `listNotes`), the quick search without a text takes the archive
  instead of leaving it out. Without the word nothing changes: a search finds archived notes with
  their mark, the quick search without a text and "All open tasks" leave them out (ADR 0032).
- `has:tasks`: notes with at least one open task, by `tasks::has_open_task`, which reads lines
  through the same `task_mark` and `for_each_line` as `open_tasks` ("All open tasks", ADR 0016):
  no second parser. A unit test holds `has_open_task` equal to `!open_tasks(..).is_empty()` over
  the lookalikes (ticked, in code, glued box, other markers). Unlike the list of open tasks it
  counts archived notes, so `has:tasks is:archived` can be answered.
- Shared notes have no categories, pin, archive state or task state here (`FilterRow`), so none
  of the four words matches one; a search with any of them hides the shared notes.
- Values and keys stay English in every language, as `open:` does; `color:` and `in:` keep
  their translated values (color names, "private"), a category is the person's own name.

### Cost of `has:tasks`
It needs text, so it reads files and is asked for only when the word is a filter.
- Notes area with a text: `search_notes(query, has_tasks)` (core `NotesService::search_with`) keeps
  only notes with an open task inside the store's search, as the quick search does (below), before
  the hits are cut to 50; a newer notes-area search stops an older one at its next file (its own counter, which the
  local channel's `/search` does not touch, so channel and window never cancel one another; a
  cancelled search answers no hits and the window has dropped its answer already).
  The window then does not call `notes_with_open_tasks` at all.
- Notes area without a text: the hub command `notes_with_open_tasks(folders)` (core
  `NotesService::notes_with_open_tasks`) scans the scopes the search lists with `scan_texts`, so
  the limits of a search hold (5000 files, 64 MiB, files above `MAX_NOTE_BYTES` or not UTF-8
  skipped), and answers the keys of the notes with an open task and `cut`. It runs on a blocking
  thread for the filters alone, and not at all without the word.
  A newer ask stops an older one at its next note (a generation number, as the backlinks have),
  and the window drops stale answers as it does for any search.
- Quick search with a text: the check is part of the store's search (`NotesStore::search_where`,
  which `search` calls without a condition): it runs where the search already reads each note,
  bounded and outside every lock, and before the hits are cut to 50, so a note with an open task
  is found however many others hold the text. An earlier version read each hit again through
  `read_note`, which takes the scope lock and syncs the folder: measured 8 s over 5000 notes and
  12 s for 6 hits while another program held `.lock`, and saving waited as long. The search asks
  "cancelled?" before every file, so a newer quick search stops it at once. Without a text the
  notes with an open task come from one `scan_texts_until` pass (asked before every file too,
  also a skipped one), then the usual newest-first walk. The quick search has its own counter,
  so the notes area and the quick search never cancel one another. The window sends only its
  text as before.
- Measured (release build, 5000 notes of about 2 KB each, every note holding the text, half of
  them with an open task, test data under `tests/.tmp/`, `measure_has_tasks_over_5000_notes`):
  the search for the text alone 0.64 s the first time and 0.43 s the second, with `has:tasks`
  0.42 s and 0.36 s. The task check costs no more than building the hits it saves.
- The notes area says calmly when the task look was cut (`search.tasksCut`, only the look without
  a text can be cut, also without hits):
  the answer's `cut` is kept with the hits, which count as current only for the query, the
  text and the `has:tasks` state they were found for, so a deleted category that turns its word
  into text never shows the stale list of every note.
- The other filters (category, pin, archive, color, place) still act on the hits the search
  returned (at most 50), not on the whole folder, as before; only `has:tasks` is decided before
  the cut.

### Surface
- Both search fields' tooltip (`search.filtersTip`, 12 languages) names the four words in short;
  its words are real filters in every language, tested in both layers.
- Filter suggestions (0.9.0): under both fields a listbox offers the words the last, unfinished
  word of the text may become (`suggestFilters`, pure and tested): `is:pinned`, `is:archived`,
  `has:tasks`, `open:`, `in:private`, `color:<color>`, `category:<name>` and `in:<project>` (a
  name with spaces by its first word, as the parser splits at spaces). They start at two
  characters, offer at most 8 words and only for the word at the end of the text. The field is an
  ARIA combobox (`aria-controls`, `aria-activedescendant`); Up and Down choose, Enter or Tab take
  the chosen word (`matchSuggestKey`), Escape closes the list before it clears the text or closes
  the window. While no word is chosen, Enter and Tab keep their meaning (the quick search opens
  its first note). The help text of the tooltip is also the field's `aria-describedby`. The quick
  search offers the fixed words and colors only, no category or project names: its window may
  only search, open and close (`capabilities/search.json`), and names would need a new command.
  8 new texts (`search.suggestions`, `search.suggest.*`) in all 12 languages.
- Security: the command is hub only (`allow-notes-with-open-tasks` in `capabilities/hub.json`),
  takes the same folder list `open_tasks` takes (capped at `MAX_SCOPES`, validated by
  `folder_key`) and answers scope key and ID only, no text. The quick search window gets no new
  command and learns no category, pin or task.

### Evidence
`search_filters.rs` and `src/searchFilters.test.ts` (shared cases for the new words, the tip in
all twelve languages), `tasks.rs` (`has_open_task_agrees_with_the_open_tasks`), `service.rs`
(`notes_with_open_tasks_follow_the_rule_of_the_task_list`, `a_newer_ask_stops_the_task_scan`),
`quick_search.rs` (`the_filters_of_the_archive_the_pin_the_categories_and_the_tasks_narrow_the_hits`,
`a_newer_task_look_stops_the_older_one`), `src/NotesArea.test.tsx` (the four filters with a text
and alone, the task look only for `has:tasks`, the suggestions with the person's categories and
their keys), `service.rs` (`search_with_has_tasks_finds_a_note_behind_the_first_hits`,
`the_plain_search_does_not_count_as_a_newer_notes_area_search`), `src/searchFilters.test.ts`
(`suggestFilters`, `acceptSuggestion`), `src/shortcuts.test.ts` (`matchSuggestKey`),
`src/SearchWindow.test.tsx` (the suggestions in the quick search).

Known, not new: U+FEFF and U+0085 split words differently in the two parsers (Rust's
`split_whitespace` against the window's `\s`); this predates the addendum and is left as it is.
