---
title: "ADR 0063: Reading width, focus mode, outline and folding"
type: decision
status: accepted
superseded_by:
tags: [notes, ui, editor, shortcuts, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0063: Reading width, focus mode, outline and folding

## Context
On a wide window a line of an open note ran up to 960 px, far more than one reads with ease. Long
notes had no overview, and the list and the sidebar stay in sight while one only wants to write.

## Options
| Question | Options | Chosen |
| --- | --- | --- |
| Width | a switch in the settings; one measure for everybody | one measure, no switch: a narrower or wider window and the text size already change it |
| Folding | `codeFolding` of `@codemirror/language`; a field of our own | our own: `codeFolding` opens only for a cursor inside the fold, so an undo, a match at its edge or Backspace below it would change text nobody sees |
| Headings | the editor's Markdown tree; a scanner over lines | the scanner (`headingScan.ts`): the tree is parsed step by step and is away in very heavy notes |
| Outline in a narrow page | an overlay or a menu of its own; the command search | the command search: no new control |
| Key of the focus mode | `Ctrl+Shift+letter`; `F11` | `F11`: unused in the app, and known as "only this". macOS shows the desktop with it, so there `Shift+Cmd+F` |
| Key for folding | `Ctrl+Shift+[`; `Ctrl+.` | `Ctrl+.`: the bracket cannot be typed on a German layout with these keys |

## Decision
- **Reading width.** Lines are 44 times the text size wide, about 80 characters, and grow with the
  size of the text. The text stands in the middle; with line numbers it starts behind their column.
  Wide tables and code blocks reach into the free room at the end of the line before they scroll or
  wrap. A press beside the text sets the cursor. Print is unchanged: a sheet of A4 already has a
  good measure.
- **Focus mode.** `F11`, the menu View or the command search leave only the note. `F11`, `Escape`
  or the button at the top right bring everything back. Escape belongs to whatever is open first:
  search, menu, chat, selection bar. What must not go missing stays: "Not saved", notices, a held
  draft, the warnings of a locked note, a running dictation. It ends with its note, and when a
  level, a project or a saved search is chosen, as their list would stay hidden. It is not stored. It works for private, shared and locked notes.
- **Outline.** From three headings and 30 lines on, and with at least 820 px for the page, the
  headings stand at its end, the current section marked. It holds in the editor and in the
  preview. Everywhere else, and in the focus mode, every heading is in the command search ("Go
  to: ..."), only once something is typed. Headings are `#` to `######`; lines in code blocks do
  not count, and neither do headings underlined with `===` or `---`, which the editor treats as
  text and a line, nor those within a list or a quote, which belong to their item. A link in a
  heading shows only its text. While the search is open, the outline begins below its bar.
- **The scanner follows the preview.** It goes through the block rules of markdown-it line by line
  (lists, quotes, fences, indented code, tables). A test compares both on random texts, so they
  cannot drift apart unseen; a fence right behind the mark of a list once hid all the rest.
- **Folding.** A button behind each heading (seen on hover, at the cursor and on touch), `Ctrl+.`
  and three commands. Only the drawing changes. The rules:
  - A person's change that would take hidden text away does not happen; it opens the section, and
    the same key does it the second time.
  - Undo, replacing, a found match, a jump and a proposal of the AI open what they touch.
  - Dictated words over a selection with hidden lines open the section and go behind the selection:
    nothing is deleted, and nothing said is lost. In front of a heading they get a line of their own.
  - A selection that takes hidden lines along shows it: the mark "n lines" wears its color.
  - The cursor never rests behind the mark of a folded section.
  - A change from outside keeps a fold as long as its section is still there.
- **A fold is not remembered** over another note, a reload or a restart. A note then always opens
  with all of its text, and nobody misses a part folded away weeks ago. Remembering would also need
  a place in the shared notes folder or a second truth beside it.
- **Sticky notes have none of this:** they are small, and their width is chosen by hand.

## Consequences
- What draws a frame around lines (code, tables) has to pass `shownFrames`, or the frame of hidden
  lines closes around the next visible one.
- A new head of a note needs `FocusLeave`, and its parts are hidden in the focus mode unless
  `styles.css` names them.
- Every `.note-body` of the main window needs the ref `followRoom` (`pageRoom.ts`); without it the
  text still has its measure, but wide tables get no more room and the outline does not appear.
- The outline waits for a pause of 250 ms while typing; headings are read again only when a line
  that shapes sections changed.

- Lines and blocks of the editor have no vertical margin, only padding: CodeMirror does not count
  margins, and clicks and arrow keys below them reach the wrong line (`editorMargins.test.ts`).

## Evidence
Measured on 2026-12-25 in headless Edge with the README harness: a made-up note of 5012 lines and
358 headings, one letter typed 150 times at three places, time from the change to the finished
layout. Before and after ran by turns, six runs each.

| Median per key | Before | After |
| --- | --- | --- |
| Middle | 3.9 ms | 4.1 ms |
| Start | 4.0 ms | 3.9 ms |
| End | 4.5 ms | 4.7 ms |

The differences are smaller than those between two runs of the same state.

The first version used a container query (`container: page`) for the width of the page. It cost
about 1.3 ms more style work per key (11 instead of 7 style passes), so `pageRoom.ts` measures the
pane instead, only when it changes its size.
