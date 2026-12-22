---
title: "ADR 0040: Quiet Markdown, a format bar on selection and a calmer sidebar"
type: decision
status: accepted
superseded_by:
tags: [ui, editor, markdown, sidebar, colors, usability]
sources: []
created: 2026-12-22
updated: 2026-12-22
---

# ADR 0040: Quiet Markdown, a format bar on selection and a calmer sidebar

## Context
The owner wants the notes area to be very easy to use. Today the editor always shows the Markdown
marks (`#`, `**`, `[[ ]]`), formatting needs Markdown or a shortcut, and the eight colors take eight
rows of the sidebar. On 2026-12-22 the owner chose three changes out of six proposed.

## Options for the marks

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Hide the marks except where the cursor is (chosen) | the note reads as finished, the file stays plain Markdown | text shifts a little when the cursor enters |
| A rich text editor of its own | no marks at all | a second document model, risk of changing people's Markdown on save |
| Leave it to the preview | nothing to build | writing and reading stay two modes |

## Decision
- **Marks:** the marks of headings, bold, italic, struck text, inline code and note links are hidden
  with decorations only, never by changing the text. They show in every line the selection
  touches while the editor has the focus, and in fenced code always. List markers, quote marks and
  numbers stay, since they carry meaning; a bullet is drawn as a dot. Copying gives the Markdown.
- **Read only** and without the focus every mark is hidden.
- **Format bar:** a small bar above a selection made with the mouse or the keyboard: bold, italic,
  struck, heading, bullet list, task, link to a note. It uses the editor's existing commands
  and names each button with its shortcut. It never takes the focus, closes with Escape and does not
  show while read only, in code blocks or for an empty selection.
- **Sidebar:** the eight colors become one row of dots under "Colors". A dot filters as its row did,
  its tooltip and accessible name carry the color's name and count, the chosen one is ringed; the
  context menu for renaming stays. Colors without notes are quieter.
- Same editor, so sticky notes and shared notes get the first two as well.

## Amendment 2026-12-22: details from building it
- After a click the marks of a line show 260 ms later, so nothing moves under the pointer; with the
  keyboard they show at once. The bar comes 280 ms after the mouse button is released.
- A stored image's address folds into its alternative text or "Image". `===` below a heading, an
  empty heading and web links stay visible. Shared notes keep `[[ ]]` and image addresses visible and
  have no link button, since links and images do not work there.
- A sticky note's fixed buttons stay, since they act on the line without a selection; while the bar
  over a selection shows, they step aside, so never two rows of buttons at once.
- Heading, list and task replace each other. New shortcuts: Ctrl+Shift+H and Ctrl+K.

## Consequences
- The preview stays for ticking and printing, but is needed less.

## Amendment 2026-12-22: the update button beside the app's name
The owner wants "Update" where Hangar has it: at the right end of the sidebar's header, beside
the logo, name and version (Hangar's `src/Sidebar.tsx`, `.sidebar-header`). While the sidebar is
folded away or closed in a narrow window, it stays at the top right of the notes before the look switch.
Exactly one of the two is drawn, and what it does is unchanged.
