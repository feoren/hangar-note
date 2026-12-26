# Hangar Note: user guide

Everything Hangar Note can do, in detail. New here? Start with the [README](../README.md).

- [First steps](#first-steps)
- [Writing](#writing)
- [Finding and sorting](#finding-and-sorting)
- [Sticky notes](#sticky-notes)
- [Shared project notes and team notes](#shared-project-notes-and-team-notes)
- [Locked notes](#locked-notes)
- [Look and comfort](#look-and-comfort)
- [Dictation](#dictation)
- [Working with Hangar](#working-with-hangar)
  - [Chat with an AI in a note](#chat-with-an-ai-in-a-note)
  - [Ask your notes](#ask-your-notes)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Command line](#command-line)
- [Where your notes live](#where-your-notes-live)

## First steps

A new installation starts with three short steps in place of the empty list: write your first note,
put one on the desktop, and find any command with `Ctrl+K`. Each has its button, in any order.
_Skip_ or your first note ends them. _First steps_ in the Help menu, or in the command search,
opens them again.

## Writing

- **Markdown with live styling.** Headings, bold, italic, strikethrough, lists and checklists show
  as you type, and the content stays plain Markdown. The marks (`#`, `**`, `[[ ]]`) show only in the
  line you are editing, so the rest reads like a finished page; code blocks show every character,
  and copying gives you the Markdown. A preview shows the rendered note.
- **Checklists that count.** Tick items right in the text; the note shows how many are done.
  _Untick all_ in the note's menu resets a checklist for the next round, and `Ctrl+Z` brings the
  ticks back.
- **Due dates for tasks.** Type `@` in a task and pick _Today_, _Tomorrow_, _Next Monday_ or a day
  of your own. The date stays plain Markdown in the text, such as `@2026-12-01`, and Obsidian's
  calendar dates are read as well.
- **Dates while you type.** Write "tomorrow 2 pm dentist" and a quiet hint at the end of the line
  says which task `Tab` would make of it, with its due date and reminder. The date and time stand
  at the start or the end of the line; where the app is not sure, it offers nothing. A time without
  a day is never offered. "Friday dentist" and "tomorrow at 9 dentist" work too. So do short forms
  such as "dentist Mon 2pm" and "Jan 12 at 7pm"; a weekday that does not fit the date written
  beside it gets no offer. `Ctrl+Z` takes it back in one step, `Escape` hides the hint for that
  line. It understands the language of the interface, only days ahead, and nothing in code, links,
  headings or tables. Shared and locked notes have no hint.
- **Insert with `/`.** Type `/` at the start of a line or after a space, and a menu offers a task, a
  list, a heading, a table, a code block, a quote, a divider, the date, the time, a link, a file and
  boxes. Type on to narrow it down; `Enter` or `Tab` inserts the chosen one.
- **Tables that look like tables.** While you write, the lines of a Markdown table stand as a grid.
  `Tab` and `Shift+Tab` go from cell to cell, and `Tab` in the last one adds a row. `Enter` goes down,
  and on an empty last row it leaves the table. The small bar below the table (`Alt+F10`) adds and
  deletes rows and columns.
- **Boxes for tips and warnings.** Type `/` and pick _Tip_, _Important_ or _Warning_, or choose
  one in the command search: a colored box with a symbol and the word. `Enter` goes on in the box,
  `Enter` on an empty line leaves it. In the text it is a quote starting with `> [!TIP]`,
  `> [!IMPORTANT]` or `> [!WARNING]`, as on GitHub, so other programs show a readable quote;
  `[!NOTE]` and `[!CAUTION]` are shown too.
- **Split and merge.** Select a part of a note, or put the cursor in a section, and choose _Move
  into its own note_ in the note's menu, the command search or the bar over a selection: the part
  becomes a note beside it, named after its first line, and a link stays in its place. Select
  several notes in the list and choose _Merge notes_: a small window shows their order and the new
  name, each note keeps its title as a heading, links to them follow, and the old notes go to the
  trash. _Undo_ takes either back, unless one of the notes was changed since. At most 100 notes
  are merged at once, and notes on the desktop have to come back first.
- **Task board.** _View_ > _Task board_, or the command search, shows the tasks of the open note
  in the columns _To do_, _In progress_ and _Done_. Drag a card, or pick it up with Space, move it
  with the arrows and drop it with Enter. Click a card to change its words; _+ Card_ adds one to a
  column. Due dates and subtasks show on the cards. The note stays plain text: a task in progress
  ends with `#doing`. _Back to text_ returns to the editor.
- **Times and repeating tasks.** After a date, `@` also offers a time and _Daily_, _Weekdays_,
  _Weekly_, _Monthly_ or _Yearly_; in the text they read like `@2026-12-01 09:00 @weekly`. Tick a
  repeating task and the next one appears right above it; one _Undo_ takes both back.
- **Reminders (Windows).** A due task sends a notification with _Done_ and _Later_ (one hour), at
  its time or, with only a date, at the time you set under _Settings_, _General_. Hangar Note has to
  be running, the tray is enough; what you missed comes as one summary at the next start. Shared and
  team notes do not remind. Windows may show the task's text in the notification, depending on your
  Windows settings also on the lock screen.
- **Images.** Copy a picture or take a screenshot and press `Ctrl+V`: it shows up below its line, in
  private notes and their sticky notes. PNG, JPEG, GIF and WebP work. A very large picture is scaled
  down as you paste it; one that moves has to stay within 10 MiB and 50 megapixels. Drag an
  image's lower right corner to change its size, and double-click the corner for the automatic size.
  With the keyboard, the arrow keys on the corner do the same, `Enter` keeps the size, `Escape`
  takes it back. The width stands in the text, as in `![Name|400](...)`.
  The images lie in the folder `assets` beside your notes, and an export takes them along. A note
  with images cannot be moved to shared notes; remove them first.
- **Files.** Attach a PDF or any other file to a private note: drop it into the text, type `/` and
  pick _File_, or choose _Attach file_ in the note's menu or the command search. Hangar Note copies
  the file, up to 100 MB, into the folder `files` beside your notes; your original stays as it is.
  The text holds an ordinary Markdown link; a card with name, type and size stands in its place,
  and the Markdown shows while the cursor is in that line. With the card focused, `Delete` or
  `Backspace` removes the link (undo brings it back). A click
  opens documents, pictures, audio and video in their usual program. Everything else, such as
  programs, scripts, web pages and office files with macros, is only shown in its folder. An export
  takes the files along. Attached files are not encrypted, so shared and locked notes take none, and
  a note with files can neither be locked nor moved to shared notes: remove the link first. When
  you changed a file after attaching it, a click says so and offers _Open anyway_ (only for the types
  that open) and _Show in folder_; a file another program has open is said so as well. Files in `files` stay there, also after
  you delete the note; to free the space, delete the folders there that no note links any more
  (earlier versions of a note may still name them). Importing exported notes brings back neither
  images nor attached files. Hangar Drive does not sync the `files` and `assets` folders.
- **A note from a screen area (Windows).** Choose _New note from screen area_ in the tray menu, the
  _File_ menu or the command search, or turn on its key under _Settings_ (`Win+Alt+S` or
  `Win+Shift+Alt+S`). The screen stands still and dims: drag over the part you want, or press
  `Enter` for the whole screen under the pointer; `Escape` or a right click cancels. The picture
  lands in a new note in _General_, shown briefly on your desktop, and the text in it can be
  searched. Hangar Note's own windows step aside for the moment. Only the chosen part is stored,
  nothing goes to the clipboard or over the network. On HDR screens the colors can look different.
- **Calculations.** End a sum with `=`, as in `Rent: 3 * 450 =`, and its result stands pale
  behind it. `Tab` right behind the `=`, or a click, writes it into the note; otherwise the note
  stays as it is. `+ - * / × ÷ ^`, brackets, percent (`200 + 19 % =` is 238) and currency signs
  work, with a comma or a point as the decimal sign; `10 : 2`, with spaces, divides. A number like
  `1.234` could mean two things, so nothing shows until another number in the sum makes it clear.
  Nothing shows either when words or signs that are not understood stand inside the sum, as in
  `3 times 4 + 1 =`.
- **Text in images.** On Windows, Hangar Note reads the text in your pasted images on your own
  computer, with the languages Windows has for text recognition; nothing is sent anywhere. The
  search and the quick search find a note by it and mark the hit. Point at an image for _Copy text_
  and _Put text into the note_. The note changes only when you ask. A new image can take a moment
  until it is found. The recognized text is kept in Hangar Note's own data on your computer.
- **Text snippets.** Save texts you type again and again, such as a greeting, under a short key
  in the settings under _Notes_. Type `;` and the key, then `Enter` or `Tab`, and the text is there;
  `Escape` keeps what you typed, and one undo brings it back. `{{date}}`, `{{time}}` and
  `{{cursor}}` work as placeholders. Snippets stay on this computer.
- **Code blocks.** Fenced code shows the colors of its language, and a small button copies the
  block without its fences.
- **A format bar and shortcuts.** Select some text and a small bar appears above it: bold, italic,
  strikethrough, heading, bulleted list, checklist item, table, a link to another note and _Move into
  its own note_. A pressed button shows what the text already has, and a second click takes it away.
  `Escape` closes the bar. A button that has a key names it, and a sticky note offers the most used
  ones at the bottom while you write.
- **Find and replace in the note.** `Ctrl+F` in a note opens a narrow bar at its top: it counts and
  marks every match, `Enter` goes to the next one. `Ctrl+H` adds replacing, one match or all at once;
  a single undo takes all of it back. Also in sticky notes, unlocked and shared notes.
- **An outline for long notes.** From three headings on, a long note shows them beside its text in
  a wide window, with the section you are in marked. One click goes there, in the editor and in the
  preview. In a narrow window, press `Ctrl+K` and type a word of the heading.
- **Fold sections away.** The small arrow behind a heading or `Ctrl+.` hides its section, and again
  brings it back; the command search folds or opens all at once. Only the view changes: saving,
  copying, printing and the search always use the whole text, and a match in a folded section opens
  it. The next time you open the note, all of it is there again.
- **Only the note.** `F11` hides the sidebar, the list and the tools of the main window. `F11`,
  `Escape` or the button at the top right bring them back. Warnings stay in sight. Of several notes
  side by side it shows the one you are in; the others are there again afterwards.
- **Notes side by side.** The main window shows up to four notes at once in the Hangar look: drag a
  note from the list onto the open one, onto its edge or onto one of the small pictures at the top,
  or press `Alt` and click it. The button with the small picture in a note's head changes the
  layout. Drag a note by its head onto another one to swap the two, or onto a small picture to choose
  another layout; let go over its own place and nothing changes. A note in the list that is open
  already swaps places the same way. Drag the gap between notes to resize them, double-click a head
  to see only that note and again to bring the others back. Each note saves on its own, the frame shows
  which one the keys and menus act on, and the same notes are there at the next start. In a window
  too small for them only the one you are in shows. Shared and locked notes open alone.
- **Quick notes.** `Ctrl+Shift+N` starts a new note that takes its title from its first line until
  you rename it with `F2`.
- **A new note in one click, from anywhere.** Pin _New note (Hangar Note)_ from the Start menu to
  the taskbar, choose _New note_ with a right click on the pinned Hangar Note, click the tray icon
  or press `Win+Alt+N`. A new sticky note opens, ready to type in. The settings change the key
  combination or switch it off.
- **Saved as you type.** There is no save button. If a save fails, one plain sentence at the
  bottom of the window says what happened and what helps, and the text stays in the editor so you
  can copy it. That holds for a new note that could not be made as well: leaving it or quitting
  tries once more and warns you first.
- **Line numbers and a status line.** A thin status line shows line, column, the character count
  and your selection, in the notes area and in every sticky note. The switch at its left end shows
  quiet line numbers beside the text. The notes area keeps one choice, all sticky notes together
  another.
- **Templates.** The arrow beside _+_ starts a checklist, a meeting or a day plan. Save any note as
  a template of your own, rename it or delete it. `{{date}}`, `{{time}}`, `{{project}}` and
  `{{branch}}` in a template become today's date, the time, the project's name and its checked out
  Git branch when a note is made from it.
- **A note for today.** One click on the calendar, in the notification area or the jump list opens
  the day's note, titled with the date (`hangar-note today` does the same).
- **A note for each branch.** In a project that is a Git repository, the branch button beside the
  calendar opens the note of the branch checked out right now, or starts it, titled with the
  branch. Switch branches and the same click leads to the other branch's note; worktrees of one
  repository share them. Hangar Note reads the branch from the repository's files and runs no Git
  command.
- **A note from the clipboard.** `Win+Alt+V` turns the copied text into a note at once, with the
  name of the program in front and the time. It shows briefly without taking the focus. Images,
  files and text a password manager marks as private never become a note.
- **An inbox note.** Copy text in any program, press the key, and it is added at the end of one
  note, after a blank line. Choose the note with _Use as inbox note_ in its menu; without one, the
  first time makes a note called _Inbox_. If that note is in the trash, archived, locked or full,
  a new inbox is made, so nothing is lost, and the message says why. A silent notification names the note and a click on it opens it; with
  notifications turned off in Windows you see only the note itself, which shows briefly on the
  desktop or changes where it already lies. The key is off until you choose one in the settings
  (`Win+Alt+I` or `Win+Shift+Alt+I`); the tray menu does the same. Text a password
  manager marks as private is never taken, and earlier versions bring back the note as it was.
- **Links between notes.** `[[Title]]` points to another note and opens it with one click. Typing
  `[[` suggests titles, and renaming a note updates the links to it. In the main window, _Links to
  this note_ under the open note lists the notes that point to it, naming the project of one from
  elsewhere.
- **Link suggestions.** When a note's text holds the title of another note, the words get a fine
  dotted line. Rest the pointer on them, or press `Alt+Shift+Enter`, for a box with _Link_ and
  _Don't suggest_; `Alt+Enter` links at once. Nothing is offered in code, headings, links or
  addresses, for short or common titles, or for a title two notes share. _Settings_ switches it off.
- **A look at a linked note.** Rest the pointer on a `[[link]]`, or press `Alt+Shift+Enter` with
  the cursor in it, and a small box shows the start of that note and how many tasks are done,
  without opening it. `Escape` closes it. It works in the main window; web links have none, and a
  link to a locked note says there is no such note.
- **Earlier versions.** Hangar Note keeps the last states of each note on this computer, in its own
  folder and never in Hangar's. Text you deleted by mistake comes back with one click, and the text
  you had before restoring is kept as a version too. A switch in the settings turns this off.
- **Bring your notes along.** _File > Import notes_ reads a folder of Markdown files, for example
  an Obsidian vault, and shows first what it will do: how many notes, which files it leaves out and
  why. The notes go to the private notes or the open project; the folder itself is only read and
  never changed. A title comes from the front matter, the first heading or the file name, links
  between the imported notes point to their new titles, and importing the same folder again adds
  only what is new.
  On Windows, _File > Import from Sticky Notes_ brings in the text of your Sticky Notes with their
  colors, from a copy of its data; Sticky Notes itself is never changed, and images are not imported.
- **Print or save as a PDF.** _Print …_ in the note's menu or `Ctrl+P` lays the note out neatly
  on paper, also from a sticky note. Choose a PDF printer in the print dialog to save it as a PDF.

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-images-light.png">
        <img alt="The note Trip to the coast in peach with a map of the route below its text: a dotted line from the station to the stops Harbor, Lighthouse and Sandy Bay; the pointer is on the map, so its upper left corner offers Copy text and Put text into the note, and the handle for resizing sits in its lower right corner" src="images/hangar-note-images-dark.png">
      </picture>
      <br><sub>An image pasted with Ctrl+V: copy the text in it, or drag the lower right corner to change its size.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-format-bar-light.png">
        <img alt="The note Weekly sync in mint with the bold words first for our own team selected; above them the format bar with bold, italic, strikethrough, heading, bulleted list, checklist item, table, link and moving the part into its own note, bold pressed. Only the edited line shows its Markdown marks" src="images/hangar-note-format-bar-dark.png">
      </picture>
      <br><sub>The format bar over a selection; only the edited line shows its marks.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-links-light.png">
        <img alt="The note Deploy steps of the project atlas-web in mint, with links to Bug triage and Performance budget in its text and, under the text, Links to this note naming Release checklist from Private and Bug triage from the same project" src="images/hangar-note-links-dark.png">
      </picture>
      <br><sub>[[Title]] links notes, and under each note the notes that link to it.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-sums-light.png">
        <img alt="The note Trip budget in mint: Train: 4 * 38.50 = 154 written out, and pale results behind House: 3 * 145 =, Bikes: 4 * 12 * 2 =, Food: 4 * 3 * 25 + 10 % = and the sum per person, 253.75" src="images/hangar-note-sums-dark.png">
      </picture>
      <br><sub>Results stand pale behind the =; Tab or a click writes them, as in the line Train.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-side-by-side-light.png">
        <img alt="Three notes side by side in one window: Trip to the coast large on the left with a map of the route, framed as the note in use, Trip budget with calculated sums at the top right and Packing list with its tasks below it, each head in its own color; the list of notes stands beside them" src="images/hangar-note-side-by-side-dark.png">
      </picture>
      <br><sub>Up to four notes at once; the frame shows the one you are in.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-task-board-light.png">
        <img alt="The note Kitchen renovation as a board with the columns To do, In progress and Done: the cards Order the worktop and Book the electrician carry a date, and Choose the tiles holds two smaller tasks, one of them ticked" src="images/hangar-note-task-board-dark.png">
      </picture>
      <br><sub>The tasks of a note as a board; drag a card into another column.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-files-light.png">
        <img alt="The note Kitchen renovation with a box marked Important, four attached files as small cards, two PDFs, a spreadsheet and a picture, each with its type and size, and the tasks below them" src="images/hangar-note-files-dark.png">
      </picture>
      <br><sub>The same note as text, with a box for what matters and four attached files.</sub>
    </td>
  </tr>
</table>

## Finding and sorting

- **Three levels.** _Private_ holds notes that belong to no project, _Project_ the notes of a
  project folder you work on in Hangar, and _Team_ shows the team notes of all your projects at
  one glance; a click opens the note in its project. `Ctrl+1` to `Ctrl+3` switch between them.
- **One search for all notes.** Search your private notes, the notes of every project and the
  shared notes you have opened at once.
- **A list in order.** The notes stand under _Today_, _Yesterday_, _This week_ and so on. _Last changed_
  at the top right of the list changes to sorting by title. A small bar in a row shows how many tasks
  of the note are done, and a check mark that all of them are.
- **Search filters.** Narrow a search with `color:mint`, `in:private` or `in:` and the start of a
  project's name, `category:` and the start of a category's name, `is:pinned`, `is:archived`,
  `has:tasks` for notes with open tasks, and `open:` for notes on the desktop, in the notes area
  and in the quick search. While you type, a short list under the field suggests the filters that
  fit. Colors go by their name in your language too, or by a name you gave them.
- **Saved searches.** The bookmark in the search field keeps a search under a name, up to 30. They stand
  in the sidebar and in the command search. `F2` renames one, a right click offers to delete it. Only
  the text of the search is kept, not the colors and categories chosen in the sidebar.
- **Find any command.** `Ctrl+K` in the main window opens the command search: type what you want to do,
  such as "print" or "blue", and press `Enter`. It says which note the command is for. With words
  selected in a note `Ctrl+K` makes a link; `Ctrl+Shift+P` opens the command search there too.
- **Quick search from anywhere.** `Win+Alt+F` opens a small search field over any program. Type,
  press `Enter`, and the note is open.
- **All open tasks at a glance.** Every unticked checklist item of your notes in one list, grouped
  by due date under _Overdue_, _Today_, _This week_, _Later_ and _No date_, and within each by
  note. A date shows as a small badge, and an overdue one says so in words, not only in red.
  Ticking a task there ticks it in its note; a click jumps to it.
- **Today.** _Today_ in the sidebar gathers what is overdue and due today, the note of today and
  the notes you edited last. Tick a task right there; a click on it opens its note at that line.
- **Calendar.** One month with your open tasks on their due days and the notes of the day. Click a
  day to see its list below. Drag a task to another day, or press `Space` on it in that list and use
  the arrow keys, then `Enter`; `Esc` cancels. Only the date changes, and _Undo_ brings it back. In a
  narrow window the days show dots.
- **Several notes at once.** `Ctrl+click` adds a note to the selection and `Shift+click` selects a
  range. A bar at the foot of the list colors, files, pins, merges, archives or deletes them together,
  and one _Undo_ takes the whole action back. If an action on many notes takes a moment, the bar shows
  how far it is, such as _150 of 500_.
- **Pinned notes.** Pin a note from its menu and it stays at the top of the list, however long ago
  you last changed it.
- **An archive for finished notes.** _Move to archive_ takes a note out of the list without
  deleting it. Search still finds it, marked as archived, and the archive button at the bottom of
  the sidebar lists every archived note with _Bring back_.
- **Show again later.** Put a note away until tomorrow, next week, in a month or a day you choose,
  from its menu or the command search. It waits under _For later_ at the bottom of the sidebar,
  where you can bring it back or change the day, and search still finds it. On its day it is back
  at the top of the list and in _Today_. There is no notification; for an hour of the day give a
  task a due date.
- **Clean up.** _Clean up_ in the app menu or the command search shows empty notes, notes with the
  same text and notes that were not changed for half a year and, as far as known, not opened. Nothing is selected for you;
  what you select goes into the archive or the trash, with _Undo_. Locked, shared and team notes
  never appear there.
- **Categories of your own.** Create them with the plus in the sidebar, each in one of the colors,
  and drag a note onto one to file it there. A click on a category filters the list. A note can be
  in several, and small dots in its row show which. Rename a category with `F2` or a double click.
- **Colors.** Sixteen fixed ones: Lemon, Peach, Mint, Sky, Lilac, Rose, Sand, Slate, Coral, Amber,
  Lime, Teal, Indigo, Violet, Cocoa and Snow. Filter the list by one or more colors, and give a
  color a name of your own, such as "Work", with `F2` or a double click.
- **Colors of your own.** The tile with a plus after the swatches opens a small picker (hue,
  strength or a hex value) with a preview in light and dark; the app keeps text readable on whatever
  you pick. Up to 24, named, changed and removed in the settings; a note keeps a color you remove.
  An older version of Hangar Note shows the nearest of the first eight colors instead.
- **A symbol per note.** Put one of 24 small signs before a title, from _Symbol …_ in the note's
  menu or by its name in the command search. It shows in the list, on cards, in tabs, on the sticky
  note, in Today, the calendar and the quick search. Hangar sees the note unchanged.
- **Pictures in the list.** A note with an image shows it small at its row or card. Switch this off
  in the settings, under Appearance. Locked and team notes show none.
- **Tools on every row.** Color a note, tick its categories, put it on the desktop or delete it
  right from its row in the list, also with a right click, the menu key or `Shift+F10`.
- **A trash that forgives.** Deleting moves a note to the trash. Bring it back with _Undo_ or from
  _Recently deleted_.
- **Take a note with you.** Export a note to a file, copy it as Markdown or show it in the file
  manager.

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-selection-light.png">
        <img alt="The notes area with the sidebar folded and Release checklist open in lemon; in the list API ideas, Weekly sync, Reading list, Trip to the coast and Shell snippets are selected, each outlined and with a check mark, and the bar at the foot of the list reads 5 notes selected, with buttons to color, file, pin, merge, archive and delete them and one to end the selection" src="images/hangar-note-selection-dark.png">
      </picture>
      <br><sub>Ctrl+click and Shift+click select several notes; the bar acts on all of them.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-tasks-light.png">
        <img alt="Open tasks in All notes, grouped by due date: under Overdue the task Date picker jumps a month of Bug triage with the red badge Overdue: Tue, Dec 8; under Today one task each of Release checklist, due 4:30 PM, and Deploy steps; under This week Tag the release, due Tomorrow, 9:00 AM; under Later Send the agenda, due Mon, Dec 14, 8:30 AM, with the badge Weekly; under No date Find a place for dinner of Trip to the coast; each note in its color and naming its place" src="images/hangar-note-tasks-dark.png">
      </picture>
      <br><sub>Open tasks by due date, some with a time or a repeat.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-search-light.png">
        <img alt="The quick search with deploy typed and three notes found: Deploy steps and Bug triage in atlas-web and Release checklist in Private, the first one chosen; the foot reads Enter opens, Esc closes" src="images/hangar-note-search-dark.png">
      </picture>
      <br><sub>The quick search opens over any program with Win+Alt+F.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-filters-light.png">
        <img alt="The notes area with has:tasks in the search field and the five notes with open tasks found in two places, Release checklist, Weekly sync and Trip to the coast in Private and Deploy steps and Bug triage in atlas-web, each row naming its place and how many of its tasks are ticked; Deploy steps open beside them in mint" src="images/hangar-note-filters-dark.png">
      </picture>
      <br><sub>Filters such as has:tasks, is:pinned or category: narrow any search.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-colors-light.png">
        <img alt="The dialog Change color over the settings: a sample note in light and in dark, a slider for the hue, one for the strength and the hex value; behind it the sixteen fixed colors, six own ones with their names and the plus for another" src="images/hangar-note-colors-dark.png">
      </picture>
      <br><sub>The picker for a color of your own, with its preview in light and dark.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-archive-light.png">
        <img alt="The Archive page with six finished notes from Private, atlas-web and atlas-api, newest change first, each with its color, its place, when it last changed, a Bring back button and a delete button" src="images/hangar-note-archive-dark.png">
      </picture>
      <br><sub>Finished notes leave the list for the archive and come back with one click.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-calendar-light.png">
        <img alt="The calendar for December 2026 with short tasks on their days, today marked and one overdue task in red; small signs mark the days that have a note, and below the month stand the three tasks of today, one of them weekly" src="images/hangar-note-calendar-dark.png">
      </picture>
      <br><sub>The month with its tasks; drag one to another day, and only its date changes.</sub>
    </td>
  </tr>
</table>

## Sticky notes

- **Any note on the desktop.** One click puts a note into its own small, frameless window that
  stays visible next to any program. Its header moves the window.
- **Only the note at rest.** The buttons of a sticky note show when you point at it or reach them
  with `Tab`, and step aside while you type. The formatting bar and the status line at its foot come
  too where no text is below them: in a short note, or at the end of a long one. The text never
  moves. What you need to know stays in sight: a note that is not saved, was changed elsewhere, is
  read-only, shared or locked. With touch, a pen or high contrast the buttons always stay.
- **Several notes in one window.** The plus beside the last tab adds a new note as a tab, and
  _Attach as tab_ in a note's menu in the list adds an existing one. Each tab has its note's color.
  Drag a tab to move it, or give it back a window with _Move to its own window_ in the menu. Choose
  in the settings whether new sticky notes open as tabs or in their own window.
- **Keep on top.** A sticky note can stay above all other windows.
- **Docks into place.** While you drag a sticky note, it snaps to the edges of the screen and to
  other sticky notes. Hold `Alt` to move it freely.
- **Rolls up.** A double click on its title bar rolls a sticky note up to just its title, and
  another rolls it out again, also from its menu. Its height is kept.
- **See-through when not in use.** From its menu a sticky note turns half transparent while you
  work elsewhere, and comes back fully the moment you point at it or switch to it.
- **Only with its project.** The sticky note of a project's private note can show only while
  Hangar works in that project: switch to another project's session and it steps aside, come back
  and it is there again at the same place. Worktrees and subfolders of the project count. Without
  Hangar every sticky note stays visible, and the notes area marks one that is hidden right now.
- **Only with one program.** On Windows, _Show only with one program_ in a sticky note's menu ties
  it to one of the programs that are open: it shows above that program and steps aside when you
  switch to another. Clicking the note or working in another window of Hangar Note keeps it as it
  is. The notes area says why a note is hidden and offers _Always show_. Stored are the program's
  file name and the name the program calls itself (such as "Microsoft Excel"), never a path or a
  window title. A note follows either its project or a program.
- **Back where you left it.** Sticky notes reopen at their last position and size when the app
  starts again. A position that is no longer on any screen moves onto the main screen, and
  _Arrange sticky notes_ in the notification area and the View menu lines them all up.
- **Desktop sets.** _Desktop sets_ in the View menu saves which sticky notes lie where, with
  their sizes and tabs, under a name such as "Work". _Show_ there, or the set's name in the
  notification area, brings that arrangement back; the other sticky notes go back into the list,
  saved first. One that cannot save stays. Deleted or archived notes of a set are left out, and
  the dialog says how many. Shared notes stay as they are.
- **One editor per note.** While a note sits on the desktop, its sticky note is the only place that
  edits it, so two windows never overwrite each other. _Edit here_ takes it back into the notes
  area.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-sticky-light.png">
        <img alt="A desktop with a program window and two sticky notes docked to each other at the right edge of the screen: Trip to the coast in peach, being edited, with line numbers, one of three checklist items ticked and the format bar at its bottom, and below it Gift ideas in a color of its own" src="images/hangar-note-sticky-dark.png">
      </picture>
      <br><sub>Sticky notes dock to each other and to the edge of the screen; line numbers are one switch away.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-tabs-light.png">
        <img alt="A sticky note window over a program window with three tabs, each in the color of its note: Trip to the coast in peach, open with its checklist, Release checklist in lemon and API ideas in sky; the plus beside the last tab adds another" src="images/hangar-note-tabs-dark.png">
      </picture>
      <br><sub>Several notes in one window; Ctrl+Tab goes to the next one.</sub>
    </td>
  </tr>
</table>

## Shared project notes and team notes

- **Encrypted notes in the repository.** A project folder that is a Git repository can hold shared
  notes in Hangar's encrypted format. They open under _Shared_ beside the project's private notes,
  with their own colors, and travel with the repository.
- **For you alone, with a recovery code.** Turn shared notes on once and keep the recovery code.
  It unlocks them on any other computer; on this one the key stays in the system's keychain.
  Hangar does not need to run.
- **Only the notes you confirmed.** If a project holds shared notes you have not confirmed on this
  computer, or ones that do not open the notes lying there, they stay closed and Hangar Note asks
  first. Everyone with access to them can read what you write there afterwards, and notes that do
  not belong to them do not open with them. If in doubt, ask your team.
- **Moving a private note there keeps its old text here.** The shared note is encrypted, but the
  private one stays in _Recently deleted_, unencrypted, and keeps its earlier versions. Hangar Note
  removes neither by itself; the settings can delete all earlier versions.
- **For your team, through Hangar.** A team's notes open and save while Hangar runs. Hangar keeps
  the team keys; Hangar Note asks Hangar to open and seal each note and never holds the key ring.
  A note still sealed with an old team key stays marked until someone edits it.
- **Safe with both apps.** Hangar and Hangar Note take the same lock before they change a shared
  note and check that nobody changed it meanwhile. A note changed elsewhere is never overwritten:
  your text is kept as a copy.
- **Like any other note.** Shared notes go on the desktop as sticky notes, go to Hangar, move to
  the trash, and keep earlier versions, which stay encrypted on this computer.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-shared-light.png">
        <img alt="The Project level with the folder atlas-web: its private notes Deploy steps, Bug triage, Design review and Performance budget, below them the group Shared in the repository with the encrypted notes Architecture decisions, Onboarding and Release train, each in its own color, and the quiet line 2 note changes not committed yet; the private note Bug triage open in rose, with a link to Deploy steps" src="images/hangar-note-shared-dark.png">
      </picture>
      <br><sub>Shared project notes: encrypted in the repository, open beside the project's private notes, for you alone or for your team.</sub>
    </td>
  </tr>
</table>

## Locked notes

Some notes are nobody else's business, even on a shared desk. A locked note is encrypted, and only
your recovery code or Windows Hello opens it.

- **Set up once.** Open _Locked notes_ on the left and choose _Set up_. Copy the code or save it as
  a file, somewhere that is not on this PC, type two of its groups back, and add Windows Hello if
  you like.
- **Lock a note.** Choose _Lock note_ in the menu of a private note. It leaves the list and moves to
  _Locked notes_, where you can also write new ones. _Remove lock_ makes it an ordinary note again.
- **Open them.** Choose _Unlock with Windows Hello_ or _Type the code_. Your locked notes then look
  like all the others, with list, colors and footer. A small lock beside each title shows that they
  are locked notes. Until you unlock them, the app shows only how many there are.
- **Locks itself.** After 5 minutes without input everything closes again; the settings offer 1, 5
  or 15 minutes. `Win+L`, standby, signing out and quitting always lock, and so does _Lock now_.
- **On the desktop too.** A locked note can be a sticky note. While it is locked it shows only a
  lock and _Unlock_, never its title.
- **Search, trash and earlier versions** work inside _Locked notes_ while they are open. The search
  over all notes never finds a locked one.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-locked-light.png">
        <img alt="The page Locked notes after unlocking: above the list the words Locked notes with a lock, the button Lock now and a menu; in the list Router at home, Present for Mia, Bank appointment and Letter to myself, each with its color and a small lock; Router at home is open in blue with a lock beside its title and the footer; in the sidebar Locked notes is chosen, with the number 4" src="images/hangar-note-locked-dark.png">
      </picture>
      <br><sub>Unlocked, they look like all other notes; the lock tells them apart.</sub>
    </td>
  </tr>
</table>

Good to know before you lock something:

- **Who can open them.** Anyone with your code, and with Windows Hello anyone who knows your Windows
  PIN, which can be guessed from a stolen disk if the PC has no TPM. Confirm Hello only right after
  you chose _Unlock_: another program that gets you to confirm it can keep access to all your locked
  notes.
- **While they are open**, other programs running under your account can read them. A lock protects
  closed notes, not a PC with malware on it.
- **What stays visible.** The number, times and approximate sizes of locked notes stay visible, and
  anyone who can write to the folder can delete them. Keep a backup.
- **Lost code, lost notes.** Without the code and without Hello nobody can open the notes, and we
  cannot either. _Start over_ gives you a new place with a new code; the old notes stay closed.
- **Earlier copies stay readable.** Backups, the Git history, the trash of a cloud folder or a chat
  with an AI may still hold the text from before. If a note held passwords, change them.
- **Turn on drive encryption.** Traces of the text from before may stay on the disk, and only an
  encrypted drive keeps them from someone who takes the PC.
- **Only on this PC.** The note disappears from Hangar, and with Hangar Drive from your other
  computers too. Locked notes do not travel with Hangar Drive yet.
- **Saved searches stay readable.** A saved search stays readable even when a note it was made for
  is locked. Delete it if its words give something away.
- **What a locked note cannot do:** hold pictures, remind you of due tasks, be printed or exported,
  go to Hangar or be used in a chat with an AI. A note with pictures cannot be locked.

## Look and comfort

- **Two looks.** _Hangar_ (the default) shows three columns with everything at a glance, like
  Hangar, and switches to a narrow layout in small windows. _Paper_ shows notes as colored cards on a
  free board, with checklists you tick right on them; a note opens as a sheet only when you choose
  it. Sticky notes follow the chosen look. A small switch at the top right changes the look.
- **Cards where you want them.** In the Paper look, drag a card to any place on the board; it stays
  there, also after a restart. Cards may overlap, and the one moved last lies on top. Cards you have
  not moved fill the free room by themselves. Several selected cards move together, and `Alt` with
  the arrow keys moves a card without the mouse. _Tidy up cards_ at the top puts the cards shown
  back in columns, and _Undo_ brings your places back. In a narrow window the cards stand in one
  column.
- **Fixed, Snap or Free.** The small switch at the top of the cards chooses how they move. _Fixed_
  means cards cannot be moved, so nothing slips by accident; you can still drag a note onto a
  category, and cards you never placed still follow the order of the list.
  _Snap_ lines a moved card up on a grid: an outline shows where it will lie, and it takes the next
  free place instead of covering a card you placed. _Free_ leaves a card exactly where you drop it.
  Switching moves no card.
- **Text size.** Hold `Ctrl` and turn the mouse wheel over a note, or press `Ctrl+Plus` and
  `Ctrl+Minus`; `Ctrl+0` brings the normal size back. The size goes from 70 to 250 percent, shows
  for a moment when it changes, and holds for all notes and sticky notes, also after a restart. Only
  the text and its line numbers change; buttons, lists, cards and prints keep their size.
- **Lines of a good length.** However wide the main window is, a line stays about 80 characters
  long. Wide tables and code use the free room beside the text.
- **Font.** Choose the font of your notes in the settings, where each one shows a sample of itself.
  It applies to the text of all notes, also in sticky notes, on cards and in print; code keeps its
  fixed-width font. The fonts come with the app and work offline. Without a choice, notes use the
  system's font.
- **Lines in the list.** Choose in the settings, under Appearance, whether a note takes one line
  (title and time), two (with the start of its text) or three (with its first two lines).
- **Spacing.** Choose _Compact_, _Normal_ or _Airy_ for the list and the sidebar, in the settings
  under Appearance or in the command search.
- **Light or dark.** Follow the system or switch with one click at the bottom of the sidebar.
- **Color themes.** Pick one of twelve in the settings, under Appearance, from Paper to Ocean to
  High contrast, and the accent color for buttons, selection and links. The app remembers one light
  and one dark theme, and the switch in the sidebar changes between them.
- **As much of a note's color as you like.** In the look Hangar an open note wears its color on its
  head and its edge, and the text stands on the theme's own background. _Whole note_ in the
  settings, under Appearance, colors all of it. Sticky notes and the look Paper always do.
- **A sidebar that gets out of the way.** Resize it by dragging, fold it away with the round button
  on its edge or with `Ctrl+Shift+S`.
- **In the notification area.** A click on the tray icon opens a new sticky note. Its menu offers
  _All notes_, _New note_, _Note for today_, _Show all notes_ (brings every sticky note to the
  front), _Arrange sticky notes_ and _Quit_.
- **Light on memory.** A closed main window gives its memory back after five minutes, hidden
  windows save memory, and each window loads only your language.
- **Updates in one click.** Hangar Note looks for a new version once a day and offers it as an
  _Update_ button beside the app's name at the top of the sidebar, as in Hangar, in the settings and
  in the tray menu; with the sidebar folded away it sits at the top right of the notes.
  _Help > Check for updates_ asks right away. It installs only when you click, after every open note
  is saved, and only an update signed with the release key.
- **One instance.** Starting Hangar Note a second time brings the running app to the front.
- **Start with the system**, if you like, and keep the notes area on top.
- **Twelve languages.** English, German, Greek, Spanish, French, Italian, Japanese, Polish,
  Portuguese, Russian, Turkish and Chinese, as in Hangar.
- **Usable by keyboard.** Menus, the level tabs, the sidebar and the look switch work with the
  arrow keys, and _Help > Keyboard shortcuts_ lists the keys that matter.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-paper-light.png">
        <img alt="The Paper look: ten notes as colored cards lying freely on a board, some with a symbol before the title, three with a small picture, and some with checklists to tick right on the card; at the top the button Tidy up cards and the choice of Fixed, Snap and Free, set to Free" src="images/hangar-note-paper-dark.png">
      </picture>
      <br><sub>Cards in the Paper look stay where you drag them; the switch at the top chooses Fixed, Snap or Free.</sub>
    </td>
  </tr>
</table>

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-themes-light.png">
        <img alt="The settings with their menu on the left, from General to Sync and apps, and Appearance open: Same as system chosen, the twelve themes as small previews from Light to High contrast, Paper for a light system and Ocean for a dark one, and the spacing Compact, Normal or Airy, set to Normal" src="images/hangar-note-themes-dark.png">
      </picture>
      <br><sub>The settings with the color themes: one for a light system, one for a dark one.</sub>
    </td>
  </tr>
</table>

## Dictation

Speak instead of typing. Recognition runs on your PC only; no audio and no text leaves it. On
Windows and Linux the processor needs AVX2 (most PCs since 2014); without it the settings say so.

- **Turn it on** under _Settings > Dictation_. Choose the key (Right Ctrl, `F8`, `F9`, `F10` or
  `Ctrl+Shift+Space`), the spoken language (automatic or a fixed one) and a speech model: _Base_
  (about 60 MB, fast) or _Small_ (about 190 MB, fewer mistakes). The model is downloaded from
  Hugging Face only after you agree. If Hangar already has the model on this PC, Hangar Note uses
  that file and never changes it.
- **Dictate:** hold the key, speak and let go, or click the microphone button by the format bar
  and click again to finish (or cancel while it is being recognized). The text appears at the cursor and replaces a selection; one undo
  takes it back. A recording is at most one minute.
- **The right note.** The text goes into the note you started in. If that note is not open any
  more when the text is ready, it is shown with _Copy_ and _Discard_ instead of being written
  anywhere else.

## Working with Hangar

Hangar Note is built to work next to the Hangar desktop app.

- **Your Hangar notes, in place.** Hangar Note reads and writes Hangar's private notes in Hangar's
  folder and file format. Nothing is migrated, so either app can be updated or removed on its own.
  Colors, categories and sticky note places live in Hangar Note's own files and never in Hangar's,
  so Hangar reads its files as before.
- **Both apps can write at once.** Hangar Note takes a lock around every change of Hangar's index
  files, checks that a note did not change since it was opened before it saves, never creates or
  moves a file over an existing one, and picks up changes made in Hangar within about a second. If
  a note changed in Hangar meanwhile, Hangar Note does not overwrite it and offers to reload or
  copy your text.
- **A command line for Hangar.** It opens a note or a project, starts a quick note or saves text as
  a new note. Hangar will use it to start Hangar Note (see [Command line](#command-line)).
- **A local channel.** A running Hangar Note listens on a token-protected loopback channel, through
  which Hangar will use it (see [Security](development.md#security)).
- **Send a note to an agent.** _Send to Hangar_ in a note's menu lists Hangar's running agent
  sessions. The note waits at the chosen session until you paste or discard it there, and its row
  shows that it is waiting.
- **Kept on your server with Hangar Drive.** When [Hangar Drive](https://github.com/feoren/hangar-drive)
  is installed, Hangar Note asks it once to sync the notes folder; you confirm that in Hangar Drive.
  A small cloud then marks every note that is on your server, Hangar Drive's logo at the top right
  and in every sticky note shows whether everything is there or notes are still on their way, and
  the settings say where syncing stands. Shared notes and team notes in a repository travel with
  Git instead. Without Hangar Drive nothing changes. The details are in
  [ADR 0006](wiki/pages/decisions/0006-sync-through-hangar-drive.md).

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-to-hangar-light.png">
        <img alt="The dialog Send to Hangar over the note Gift ideas, listing four running agent sessions of Hangar with their state, agent and project, the first one chosen; in the list behind it small marks show that API ideas and Trip to the coast already wait in Hangar" src="images/hangar-note-to-hangar-dark.png">
      </picture>
      <br><sub>Send to Hangar: the note waits at an agent session until you paste it there.</sub>
    </td>
  </tr>
</table>

> Both apps follow the same rules for editing the same notes, for private notes since Hangar 0.18
> and for encrypted project notes since Hangar 0.19: a change from the other app is never
> overwritten. The details are in
> [ADR 0005](wiki/pages/decisions/0005-shared-notes-folder.md) and
> [ADR 0021](wiki/pages/decisions/0021-solo-vaults.md).

### Chat with an AI in a note

While Hangar is installed, the sparkle button of a note (or `Ctrl+Shift+A`) opens a chat at its
foot. Ask for a change ("make tasks out of this"), ask a question about the note or click one of the
ready suggestions, such as _Summarize_. Hangar runs the model, so it has to be running; if it is not,
the chat offers to start it.

- **You keep or discard.** The AI writes into the note while you watch: old lines struck
  through, new ones marked. The note is locked meanwhile and its file stays as it is until you
  choose _Keep_; one undo brings the old text back. _Stop_ ends it at any time. With text selected,
  only that part is changed.
- **Choose the model.** The button at the foot of the chat opens every model Hangar offers, sorted
  by provider and with a search. A provider you start appears by itself. Where a model can work more
  or less thoroughly, you choose a level from _Low_ to _Maximum_: higher is more thorough, but slower
  and more expensive. The full choice and the levels need Hangar 0.25.0 or later; an older Hangar
  offers a shorter list.
- **Where your text goes.** The button names the place of every model that is not on this computer.
  Before a note first goes to a provider, Hangar Note asks. Your consent then covers all models of
  that provider and lasts until you reset it in the settings. Shared and team notes go to models on
  this computer only. A server on this computer (`127.0.0.1`) counts as this computer, although it
  can pass your text on; Hangar Note cannot see that.
- Your questions and the answers are not stored.

Models on a cloud provider can cost money or quota there.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-chat-light.png">
        <img alt="The note Weekly sync in mint with the chat at its foot: under Next steps two bullets struck through and below them the new tasks Send the offer to the team and Book the meeting room for Thursday; in the chat the request Make tasks of the last points, the answer, the buttons Keep and Discard, and the model qwen3:8b on this computer" src="images/hangar-note-chat-dark.png">
      </picture>
      <br><sub>The change stands in the note, and the file stays as it is until you choose Keep.</sub>
    </td>
  </tr>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-models-light.png">
        <img alt="The window for choosing the model of the AI chat: a search, then the models under their providers Ollama and Claude, each provider with the place your text goes to; Claude Sonnet is chosen, and below it the thoroughness stands on Medium between Low and Maximum" src="images/hangar-note-models-dark.png">
      </picture>
      <br><sub>Every model by provider, with a search and the levels of the chosen one.</sub>
    </td>
  </tr>
</table>

### Ask your notes

_Ask your notes_, in the sidebar, the View menu and the command search, answers a question from all
your private notes. It needs Hangar, like the chat in a note, and uses the same models.

- **The passages are chosen on this computer.** The app looks for the words of your question in the
  titles and texts and takes the best matching notes, at most eight. A short note goes whole, of a
  long one the matching parts and what stands around them.
- **You see what is sent, and where.** For a model on another computer or in the cloud nothing
  leaves before you press _Send_: every note and passage is listed, you can leave notes out, and
  the full text is one click away. If a note changes in the meantime, you are shown the new text
  first. A model on this computer answers at once and shows what it got.
- **Sources.** The numbers in the answer open the note at that place.
- **Never searched:** locked notes, the trash and shared or team notes. The archive only if you
  tick it. Images and the content of attached files never go along; the name of a file does where it
  stands in the text.
- **Asking further.** A further question takes the earlier ones and their answers along, at most six,
  while they go to the same place. _Start over_ begins without them.
- The words have to occur: a note that says the same thing in other words is not found.
- If a note of an answer is locked or deleted for good afterwards, the page is emptied.
- Questions and answers are not stored. _Answer as a new note_ keeps one.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="images/hangar-note-ask-light.png">
        <img alt="The page Ask your notes: the question What do we still have to do before the release, the answer with small numbers, and below it the notes it comes from, Release checklist with the text that was sent, shown at its done and open tasks, Deploy steps and Weekly sync; the model is qwen3:8b on this computer" src="images/hangar-note-ask-dark.png">
      </picture>
      <br><sub>An answer with its sources; each number opens the note at that place.</sub>
    </td>
  </tr>
</table>

## Keyboard shortcuts

On macOS (planned) `Cmd` takes the place of `Ctrl`. No shortcut takes a `Ctrl+letter` that the
editor needs for typing.

- `Ctrl+Shift+N` in the notes area: quick note, titled by its first line
- `Ctrl+N` in a sticky note: a new sticky note
- `Ctrl+Tab`, `Ctrl+Shift+Tab` in a sticky note with tabs: next or previous tab; `Ctrl+Shift+PageUp`
  and `Ctrl+Shift+PageDown` move the focused tab
- `Win+Alt+N` anywhere in Windows: a new sticky note, ready to type in (change it or switch it off
  in the settings; `Win+Shift+Alt+N` is the other choice)
- `Win+Alt+I` anywhere in Windows, once turned on: add the copied text to the inbox note
  (`Win+Shift+Alt+I` is the other choice)
- `Win+Alt+S` anywhere in Windows, once turned on: a part of the screen becomes a note
  (`Win+Shift+Alt+S` is the other choice)
- `Win+Alt+F` anywhere in Windows: search your notes (`Win+Shift+Alt+F` is the other choice)
- `Win+Alt+V` anywhere in Windows: turn the copied text into a note (`Win+Shift+Alt+V` is the other
  choice)
- `/` in a note: insert a table, a task, a box and more
- `Tab`, `Shift+Tab` in a table: next or previous cell; `Alt+F10`: to the bar for rows and columns
- `;` and a key, then `Enter` or `Tab`: insert a text snippet
- `Tab` on a line with a recognized date: make it a task; `Escape` hides the hint
- `Alt+Enter` with the cursor in a link: open the note; `Alt+Shift+Enter`: preview it
- `F2`: rename the open note, or a color or category in the sidebar
- `Delete` on a note in the list: move it to the trash
- `Ctrl+click`, `Shift+click` on notes in the list: select several, `Ctrl+A` selects every note
  shown
- `Alt` and an arrow key on a card in the Paper look: move the card, also several selected ones; the
  arrow keys alone go to the nearest card
- `Ctrl+F` in a note: search in it, `Ctrl+H`: search and replace, `F3` and `Shift+F3`: next and
  previous match
- `Ctrl+P`: print the open note or save it as a PDF
- `Ctrl+Shift+A`: open or close the AI chat of the note
- `Shift+F10` or the menu key: open the menu of a note, a color or a category
- `Ctrl+1` to `Ctrl+3`: show the level Private, Project or Team
- `Ctrl+Shift+S`: show or hide the sidebar
- `Ctrl+K` or `Ctrl+Shift+P` in the main window: find a command by typing, for example "print",
  "blue" or "desktop"; the arrow keys choose, `Enter` runs it, `Escape` closes the search
- `F11` in the main window: only the open note, and everything back (macOS: `Shift+Cmd+F`)
- `Alt+click` or `Alt+Enter` on a note in the list: open it beside the others
- `F6` and `Shift+F6` with notes side by side: next and previous note; `Shift+F11`: only this note,
  and all of them back (macOS: `Option+Cmd+Return`)
- `Ctrl+.` in a note of the main window: fold the section at the cursor away or open it
- `Ctrl+Plus`, `Ctrl+Minus` or `Ctrl` and the mouse wheel over a note: larger or smaller text
- `Ctrl+0`: normal text size
- Hold `Right Ctrl` (or the key you chose) in a note: dictate, once it is turned on
- `Ctrl+B`, `Ctrl+I`, `Ctrl+Shift+X`: bold, italic, strikethrough
- `Ctrl+Shift+H`: heading
- `Ctrl+Shift+8`, `Ctrl+Shift+9`: bulleted list, checklist item
- `Ctrl+K` with words selected in a note: turn them into a link to a note; shared and locked notes
  have no such links
- `Escape`: close the bar over the selection; in a sticky note, once more leaves the editor and hides
  the format bar

Letter shortcuts follow the letter your keyboard layout types, so `Ctrl+B` is bold on Dvorak too.
`AltGr` never triggers a shortcut.

## Command line

These are the commands Hangar will use to start Hangar Note, and you can use them today. A command
sent while Hangar Note runs goes to the running app.

```text
hangar-note                                         open the notes area
hangar-note open [--folder <path>] [--note <id>]    open a project's notes or one note
hangar-note quick [--folder <path>]                 start a quick note
hangar-note capture [--folder <path>] [--source <name>]
                                                    save the text from stdin as a new note
hangar-note open --shared --folder <path> --note <id>
                                                    open a shared note of a project
hangar-note new [--folder <path>]                   a new, empty note
hangar-note today                                   open the note for today
```

- `--folder` takes an absolute path to a folder on this computer, not a network path or a mapped
  network drive.
- `capture` reads at most 1 MiB of UTF-8 text from stdin, saves it as a new note in that project
  (in Private without `--folder`) with the time and the folder name, and shows it. `--source`
  names where the text came from instead of the folder: 1 to 200 characters on one line.
- `new` opens a new, empty sticky note in Private. `new --folder` opens a new, empty note of that
  project in the notes area instead.
- `new` is what the Start menu shortcut "New note (Hangar Note)" runs. Pin it to the taskbar for a
  new note in one click; a right click on the pinned Hangar Note offers "New note" and "All
  notes". A click on the tray icon opens a new note too.

`capture` exits with `0` only after the app confirmed that it saved the text. Other exit codes:
`1` failed, `2` wrong command line or input, `3` the notes are read only, `4` Hangar Note runs but
did not confirm that it took the text. With no app running, `capture` starts Hangar Note itself
and keeps the text.

## Where your notes live

- **Notes:** in Hangar's notes folder, one Markdown file per note plus an index per project, on
  Windows under `%LOCALAPPDATA%\com.feoren.hangar\notes`. The format is described in
  [hangar-notes-format](wiki/pages/concepts/hangar-notes-format.md).
- **Shared notes:** encrypted in the repository, in `.hangar/notes` of the main worktree, as
  Hangar keeps them.
- **Locked notes:** encrypted, in the folder `locked` inside the notes folder. Back it up like your
  notes; without your code a copy opens nothing.
- **Hangar Note's own data:** colors, color names, categories, saved searches, text snippets, the
  days notes were opened, sticky note places, settings, the
  earlier versions of your notes and the trash of shared notes, on Windows under `%LOCALAPPDATA%\com.feoren.hangar-note`.

If another Hangar Note already writes the notes, or the folder cannot be locked, the notes open
read only and the app says so.
