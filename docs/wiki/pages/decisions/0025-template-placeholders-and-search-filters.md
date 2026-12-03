---
title: "ADR 0025: Template placeholders and search filters"
type: decision
status: accepted
superseded_by:
tags: [templates, search, quick-search, i18n, ui]
sources: []
created: 2026-12-02
updated: 2026-12-02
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
