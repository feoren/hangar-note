---
title: "ADR 0060: Tables and the slash menu"
type: decision
status: accepted
superseded_by:
tags: [notes, editor, ui, accessibility, security]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0060: Tables and the slash menu

## Context
Markdown tables were shown in the preview only as unstyled rows, and writing one meant aligning
bars by hand. Blocks such as tasks, code or dividers need their Markdown to be known by heart.

## Options: how a table looks in the editor
| Option | For | Against |
| --- | --- | --- |
| Drawn grid while the cursor is outside | reads like the preview | arrow keys jump over a replaced block, hidden characters (ADR 0024), search places, links and due dates inside it go out of sight, text moves on every click into it |
| Drawn grid with editable cells | like a word processor | a second editor with its own cursor, undo and IME |
| The source set quietly | cursor, undo, search and IME as everywhere | bars and the delimiter row stay visible; unreadable without knowing Markdown |
| The source drawn as a grid (chosen) | looks like a table, and every character stays text | the cursor has to be steered in a few places |

## Decision
- **The note stays GFM.** In the editor the lines are drawn as a table without replacing
  anything: each line is a CSS table row, each stretch up to its bar a table cell, so the columns
  line up with any font, with CJK and emoji and with a source that is not aligned. The bars are
  unseen, the cell borders stand in their places. Blanks that only pad the source and the
  backslash of `\|` take no room unless the cursor is at them. The delimiter row is folded to
  the line under the header and opens while the cursor stands in it; up and down step over it. A
  column set to the right or the middle is drawn so. Cells wrap in a narrow window. Only the rows
  in view are drawn. Preview and print draw a real table.
- **The cursor stays where it was clicked:** a click right of a short text or before the first
  bar stays in that cell, where typing would else move to the next one or add a column.
- **Keys inside a table:** Tab and Shift+Tab move between cells, Tab in the last one adds a row,
  Enter goes down, Enter on an empty last row leaves. Behind the last bar of the last line and
  before the first bar, Enter is a new line. Shift+Tab in the first cell and every Tab outside a
  table behave as before; Escape, then Tab, moves the focus out (CodeMirror's own way).
- **Rows and columns:** a bar below the table, at its right edge, reached with `Alt+F10` (the key editors use for
  their toolbar), arrows within, Escape back.
- **Aligning** happens on those steps only, never while typing. Each step is one change, so one
  undo. Wide characters count twice, `\|` is text, cells beyond the last column are kept, a column
  is padded to 40 at most.
- **Only tables of the note itself** (not in a quote or list, never in code) and up to 32,000
  characters are edited this way.
- **The "/" menu** is one more source of the existing suggestions: after a "/" at the start of a
  line or after a blank, not behind a number, not in code, links or HTML. It matches the names and
  search words of the UI language, German and English, without accents. Tab takes an entry of
  this list only. Every entry only writes text, so locked notes have it too; "Link to a note"
  only where links exist. Each entry has an icon; date and time show their value, below the name
  in a very narrow window. The list is as tall as the window allows and shows at its edge that it
  goes on.
- **A cell is one line:** breaks in text pasted, dropped or dictated into a cell become blanks
  and its bars become `\|`; text that begins and ends with a bar counts as rows and stays as it
  is. Typed bars split as ever. At the very start of a row and behind its closing bar breaks
  stay, so rows can be added that way.
- **A bar is text behind any backslash**, also behind two: so the preview (markdown-it) reads a
  row. The editor's syntax tree counts in pairs; where a header row differs by that, the table is
  not edited as one.
- **Only blanks and tabs pad a cell;** non-breaking spaces and U+FEFF are part of its text.
- **An AI proposal (ADR 0050)** strikes rows in their columns, the spoken "removed" standing in
  the first cell. New rows are drawn as rows of the same table, right where they go; a new line
  that is no row stands there too, at the price of the rows around it sizing their columns on
  their own.
- **Lists, cards and search hits** read a table as its cells set apart by " · ", without the
  delimiter row.
- **Left out:** "Image" (the only way in is pasting; a picker would be a new file function) and
  "Template" (templates start a new note, they are not put into an open one).

## Consequences
- Hidden blanks are boxes of no width, not a smaller font: boxes of another height made CodeMirror
  put a click on the wrong place (measured in headless Edge).
- Measured there at 600 and 200 px: the columns line up, clicks land in the clicked cell, and a
  note of 74,000 characters types in about 4 ms per key. The place of a character inside hidden
  trailing blanks is not exact; they show as soon as the cursor is in them.
- Simulated input in a cell is right in the headless browser; composing with a real IME
  keyboard is untried `[UNVERIFIED]`.
- "3 /" opens no menu, even where it was not meant as a division.
- On GNOME, `Alt+F10` may be taken by the window manager `[UNVERIFIED]`.
