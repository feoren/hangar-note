<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Hangar Note logo" width="96" height="96">
</p>

<h1 align="center">Hangar Note</h1>

<p align="center"><strong>Your Hangar notes, in their own app and on your desktop.</strong></p>

<p align="center">
  <a href="https://hangar.feoren.com">Website</a> ·
  <a href="https://github.com/feoren/hangar-note/releases/latest">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#getting-started">Getting started</a> ·
  <a href="#working-with-hangar">Working with Hangar</a> ·
  <a href="#build-from-source">Build from source</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Platform: Windows 10 and 11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4">
  <img alt="Built with Tauri 2" src="https://img.shields.io/badge/built%20with-Tauri%202-24C8DB?logo=tauri&logoColor=white">
  <img alt="Status: beta" src="https://img.shields.io/badge/status-beta-orange">
  <a href="https://buymeacoffee.com/feoren"><img alt="Buy me a coffee" src="https://img.shields.io/badge/buy%20me%20a%20coffee-support-ffdd00?logo=buymeacoffee&logoColor=black"></a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-light.png">
  <img alt="The Hangar Note window in the Hangar look: the sidebar with the levels Private, Project and Team, All notes with 14 notes, Open tasks, the project folders atlas-api, atlas-web and orbit-docs, the categories Release, Ideas and Personal as pills and the colors below them; the note list with Gift ideas pinned at the top, then Release checklist, API ideas, Weekly sync and three more, several with small dots in the colors of their categories; and the open note Release checklist in lemon, with line numbers, three of five checklist items ticked, a link to Deploy steps, the button To the desktop and, under the text, Links to this note naming Weekly sync" src="docs/images/hangar-note-dark.png">
</picture>

Hangar Note is a desktop notes app for people who use [Hangar](https://github.com/feoren/hangar).
It opens the notes Hangar already keeps per project, in Hangar's own folder and format, with
nothing to import or move. Write in Markdown, sort notes into categories of your own, find them
with one search from anywhere, and put any note on the desktop as a sticky note that stays next to
the work in any program. Encrypted project notes travel with the repository, for you alone or for
your whole team.

Hangar Note takes over Hangar's notes area step by step. The desktop app is open source under the
MIT license.

**Status:** beta, released for Windows 10 and 11 on the
[releases page](https://github.com/feoren/hangar-note/releases). macOS and Linux are planned. What
is built and what is planned is listed below.

## Features

### Writing

- **Markdown with live styling.** Headings, bold, italic, strikethrough, lists and checklists show
  as you type, and the content stays plain Markdown. A preview shows the rendered note.
- **Checklists that count.** Tick items right in the text; the note shows how many are done.
  _Untick all_ in the note's menu resets a checklist for the next round, and `Ctrl+Z` brings the
  ticks back.
- **Due dates for tasks.** Type `@` in a task and pick _Today_, _Tomorrow_, _Next Monday_ or a day
  of your own. The date stays plain Markdown in the text, such as `@2026-12-01`, and Obsidian's
  calendar dates are read as well.
- **Code blocks.** Fenced code shows the colors of its language, and a small button copies the
  block without its fences.
- **A format bar and shortcuts.** Bold, italic, strikethrough, bulleted list and checklist item, by
  button or by key.
- **Quick notes.** `Ctrl+Shift+N` starts a new note that takes its title from its first line until
  you rename it with `F2`.
- **A new note in one click, from anywhere.** Pin _New note (Hangar Note)_ from the Start menu to
  the taskbar, choose _New note_ with a right click on the pinned Hangar Note, click the tray icon
  or press `Win+Alt+N`. A new sticky note opens, ready to type in. The settings change the key
  combination or switch it off.
- **Saved as you type.** There is no save button. If a save fails, one plain sentence at the
  bottom of the window says what happened and what helps, and the text stays in the editor so you
  can copy it.
- **Line numbers and a status line.** The notes area shows quiet line numbers beside the text. A
  thin status line in the note's color shows line, column, the character count and your selection,
  in the notes area and in every sticky note. Sticky notes show line numbers when you switch them
  on at the bottom left of their status line; the choice applies to every sticky note.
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
- **Links between notes.** `[[Title]]` points to another note and opens it with one click. Typing
  `[[` suggests titles, and renaming a note updates the links to it. In the main window, _Links to
  this note_ under the open note lists the notes that point to it, naming the project of one from
  elsewhere.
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
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-links-light.png">
        <img alt="The note Deploy steps of the project atlas-web in mint, with links to Bug triage and Performance budget in its text and, under the text, Links to this note naming Release checklist from Private and Bug triage from the same project" src="docs/images/hangar-note-links-dark.png">
      </picture>
      <br><sub>[[Title]] links notes, and under each note the notes that link to it.</sub>
    </td>
  </tr>
</table>

### Finding and sorting

- **Three levels.** _Private_ holds notes that belong to no project, _Project_ the notes of a
  project folder you work on in Hangar, and _Team_ shows the team notes of all your projects at
  one glance; a click opens the note in its project. `Ctrl+1` to `Ctrl+3` switch between them.
- **One search for all notes.** Search your private notes, the notes of every project and the
  shared notes you have opened at once.
- **Search filters.** Narrow a search with `color:mint`, `in:private` or `in:` and the start of a
  project's name, `category:` and the start of a category's name, `is:pinned`, `is:archived`,
  `has:tasks` for notes with open tasks, and `open:` for notes on the desktop, in the notes area
  and in the quick search. While you type, a short list under the field suggests the filters that
  fit. Colors go by their name in your language too, or by a name you gave them.
- **Quick search from anywhere.** `Win+Alt+F` opens a small search field over any program. Type,
  press `Enter`, and the note is open.
- **All open tasks at a glance.** Every unticked checklist item of your notes in one list, grouped
  by due date under _Overdue_, _Today_, _This week_, _Later_ and _No date_, and within each by
  note. A date shows as a small badge, and an overdue one says so in words, not only in red.
  Ticking a task there ticks it in its note; a click jumps to it.
- **Several notes at once.** `Ctrl+click` adds a note to the selection and `Shift+click` selects a
  range. A bar at the foot of the list colors, files, pins, archives or deletes them together, and
  one _Undo_ takes the whole action back.
- **Pinned notes.** Pin a note from its menu and it stays at the top of the list, however long ago
  you last changed it.
- **An archive for finished notes.** _Move to archive_ takes a note out of the list without
  deleting it. Search still finds it, marked as archived, and the archive button at the bottom of
  the sidebar lists every archived note with _Bring back_.
- **Categories of your own.** Create them with the plus in the sidebar, each in one of the colors,
  and drag a note onto one to file it there. A click on a category filters the list. A note can be
  in several, and small dots in its row show which. Rename a category with `F2` or a double click.
- **Eight colors.** Lemon, Peach, Mint, Sky, Lilac, Rose, Sand and Slate. Filter the list by one or
  more colors and give each color a name of your own, such as "Work".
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
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-selection-light.png">
        <img alt="The notes area with Release checklist open in lemon; in the list API ideas, Weekly sync and Reading list are selected, each outlined and with a check mark, and the bar at the foot of the list reads 3 notes selected, with buttons to color, file, pin, archive and delete them and one to end the selection" src="docs/images/hangar-note-selection-dark.png">
      </picture>
      <br><sub>Ctrl+click and Shift+click select several notes; the bar acts on all of them.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-tasks-light.png">
        <img alt="Open tasks in All notes, grouped by due date: under Overdue the task Date picker jumps a month of Bug triage with the red badge Overdue: Wed, Nov 25; under Today one task each of Release checklist and Deploy steps; under This week Tag the release, due Tomorrow; under Later two tasks due Wed, Dec 2 and Sun, Dec 6; and under No date the rest, each note in its color and naming its place" src="docs/images/hangar-note-tasks-dark.png">
      </picture>
      <br><sub>Open tasks by due date: overdue, today, this week, later.</sub>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-search-light.png">
        <img alt="The notes area with has:tasks in the search field and the five notes with open tasks found in two places, Release checklist, Weekly sync and Trip to the coast in Private and Deploy steps and Bug triage in atlas-web, each row naming its place and how many of its tasks are ticked; Deploy steps open beside them in mint" src="docs/images/hangar-note-search-dark.png">
      </picture>
      <br><sub>Filters such as has:tasks, is:pinned or category: narrow any search.</sub>
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-archive-light.png">
        <img alt="The Archive page with six finished notes from Private, atlas-web and atlas-api, newest change first, each with its color, its place, when it last changed, a Bring back button and a delete button" src="docs/images/hangar-note-archive-dark.png">
      </picture>
      <br><sub>Finished notes leave the list for the archive and come back with one click.</sub>
    </td>
  </tr>
</table>

### Sticky notes

- **Any note on the desktop.** One click puts a note into its own small, frameless window that
  stays visible next to any program. The header in the note's color moves the window.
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
- **Back where you left it.** Sticky notes reopen at their last position and size when the app
  starts again. A position that is no longer on any screen moves onto the main screen, and
  _Arrange sticky notes_ in the notification area and the View menu lines them all up.
- **One editor per note.** While a note sits on the desktop, its sticky note is the only place that
  edits it, so two windows never overwrite each other. _Edit here_ takes it back into the notes
  area.

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-sticky-light.png">
        <img alt="A sticky note Trip to the coast in peach on the desktop, with line numbers 1 to 5, one of three checklist items ticked, the format bar, and the line number switch switched on at the bottom left of its status line" src="docs/images/hangar-note-sticky-dark.png">
      </picture>
      <br><sub>Any note on the desktop as a sticky note, with line numbers at one switch.</sub>
    </td>
  </tr>
</table>

### Shared project notes and team notes

- **Encrypted notes in the repository.** A project folder that is a Git repository can hold shared
  notes in Hangar's encrypted format. They open under _Shared_ beside the project's private notes,
  with their own colors, and travel with the repository.
- **For you alone, with a recovery code.** Turn shared notes on once and keep the recovery code.
  It unlocks them on any other computer; on this one the key stays in the system's keychain.
  Hangar does not need to run.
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
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-shared-light.png">
        <img alt="The Project level with the folder atlas-web: its private notes Deploy steps, Bug triage, Design review and Performance budget, below them the group Shared in the repository with the encrypted notes Architecture decisions, Onboarding and Release train, each in its own color, and the quiet line 2 note changes not committed yet; the private note Bug triage open in rose, with a link to Deploy steps" src="docs/images/hangar-note-shared-dark.png">
      </picture>
      <br><sub>Shared project notes: encrypted in the repository, open beside the project's private notes, for you alone or for your team.</sub>
    </td>
  </tr>
</table>

### Look and comfort

- **Two looks.** _Hangar_ (the default) shows three columns with everything at a glance, like
  Hangar, and switches to a narrow layout in small windows. _Paper_ shows notes as colored slips in
  a grid, with checklists you tick right on them; a note opens as a sheet only when you choose it.
  Sticky notes follow the chosen look. A small switch at the top right changes the look.
- **Light or dark.** Follow the system or switch with one click at the bottom of the sidebar.
- **A sidebar that gets out of the way.** Resize it by dragging, fold it away with the round button
  on its edge or with `Ctrl+Shift+S`.
- **In the notification area.** A click on the tray icon opens a new sticky note. Its menu offers
  _All notes_, _New note_, _Note for today_, _Show all notes_ (brings every sticky note to the
  front), _Arrange sticky notes_ and _Quit_.
- **Light on memory.** A closed main window gives its memory back after five minutes, hidden
  windows save memory, and each window loads only your language.
- **Updates in one click.** Hangar Note looks for a new version once a day and offers it as an
  _Update_ button at the top right of the notes area, as in Hangar, in the settings and in the tray
  menu; _Help > Check for updates_ asks right away. It
  installs only when you click, after every open note is saved, and only an update signed with
  the release key.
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
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-paper-light.png">
        <img alt="The Paper look: notes as colored slips in a grid with their checklists, which can be ticked right on the slip, and small dots for their categories" src="docs/images/hangar-note-paper-dark.png">
      </picture>
      <br><sub>The Paper look shows notes as colored slips with the same calm spacing as the Hangar look.</sub>
    </td>
  </tr>
</table>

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
  which Hangar will use it (see [Security](#security)).
- **Send a note to an agent.** _Send to Hangar_ in a note's menu lists Hangar's running agent
  sessions. The note waits at the chosen session until you paste or discard it there, and its row
  shows that it is waiting.
- **Kept on your server with Hangar Drive.** When [Hangar Drive](https://github.com/feoren/hangar-drive)
  is installed, Hangar Note asks it once to sync the notes folder; you confirm that in Hangar Drive.
  A small cloud then marks every note that is on your server, Hangar Drive's logo at the top right
  and in every sticky note shows whether everything is there or notes are still on their way, and
  the settings say where syncing stands. Shared notes and team notes in a repository travel with
  Git instead. Without Hangar Drive nothing changes. The details are in
  [ADR 0006](docs/wiki/pages/decisions/0006-sync-through-hangar-drive.md).

<table>
  <tr>
    <td valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-to-hangar-light.png">
        <img alt="The dialog Send to Hangar over the note Release checklist, listing four running agent sessions of Hangar with their state, agent and project, the first one chosen; in the list behind it a small mark shows that API ideas already waits in Hangar" src="docs/images/hangar-note-to-hangar-dark.png">
      </picture>
      <br><sub>Send to Hangar: the note waits at an agent session until you paste it there.</sub>
    </td>
  </tr>
</table>

> Both apps follow the same rules for editing the same notes, for private notes since Hangar 0.18
> and for encrypted project notes since Hangar 0.19: a change from the other app is never
> overwritten. The details are in
> [ADR 0005](docs/wiki/pages/decisions/0005-shared-notes-folder.md) and
> [ADR 0021](docs/wiki/pages/decisions/0021-solo-vaults.md).

## The Hangar family

Hangar is at the center, alongside apps for notes, files and backups and a server of your own for
teams. Hangar, Hangar Note, Hangar Drive and Hangar Backup are open source (MIT), hangar-server is
source-available (Elastic License 2.0). Hangar Backup is at an early stage of development with no
release yet; the others are in beta.

| Product                                                      | What it does                                                                                                                                                                                                                                                                                                                                                     | Platforms                                      |
| ------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| **[Hangar](https://github.com/feoren/hangar)**               | Run AI coding agents in parallel and as a team, all in one window.                                                                                                                                                                                                                                                                                               | Windows, Linux                                 |
| **Hangar Note** (this repository)                            | Your Hangar notes in an app of their own and as sticky notes on the desktop, with encrypted project notes for you alone or your whole team.                                                                                                                                                                                                                      | Windows 10 and 11                              |
| **[Hangar Drive](https://github.com/feoren/hangar-drive)**   | Keeps your folders the same on all your computers, end-to-end encrypted, through a server you run yourself, which also keeps every version as a backup.                                                                                                                                                                                                          | Windows 10 and 11                              |
| **[Hangar Backup](https://github.com/feoren/hangar-backup)** | Backups of Windows, Linux and macOS computers to your own server in Docker. Full, incremental and differential backups with AES-encrypted storage and deduplication, restore of whole folders or single files from the web interface. A small agent on each computer is added in one step from the browser, keeps its own schedule and resumes interrupted runs. | Windows, Linux, macOS (agent); Docker (server) |
| **[hangar-server](https://github.com/feoren/hangar-server)** | Your team's own server, end-to-end encrypted and installed with one command. Free for one person, teams need a license.                                                                                                                                                                                                                                          | Linux (Docker or native)                       |

## Planned

These parts are decided but not built yet. Follow the progress in
[`docs/wiki`](docs/wiki/index.md).

- **Hangar starts Hangar Note** from its own window, shows "Open in Hangar Note" and routes its
  daily review, capture and launcher search to it.
- **macOS 13 or later** (Apple silicon and Intel) and **Linux x64** (X11 and Wayland).
- **Signed installers.**

Not planned: sync between devices beyond Git, the Hangar relay and Hangar Drive, images and
reminders.

## Getting started

### Install

Download `Hangar-Note_<version>_x64-setup.exe` and `SHA256SUMS.txt` from the
[releases page](https://github.com/feoren/hangar-note/releases) and run the installer. The
installer is not code-signed yet, so Windows SmartScreen warns on the first start; check the file
against `SHA256SUMS.txt` first, for example with `Get-FileHash` in PowerShell. You can also
[build Hangar Note from source](#build-from-source).

### First steps

1. **Open the notes area.** Start Hangar Note. If Hangar keeps notes on this computer, they are
   there at once.
2. **Write.** Press `Ctrl+Shift+N` for a quick note and start typing; it saves as you type.
3. **Sort.** Create a category with the plus in the sidebar, drag the note onto it, and click the
   category to filter the list.
4. **Put it on the desktop.** Choose _To the desktop_ on the note. It opens as a sticky note and
   comes back after a restart.

### Keyboard shortcuts

On macOS (planned) `Cmd` takes the place of `Ctrl`. No shortcut takes a `Ctrl+letter` that the
editor needs for typing.

- `Ctrl+Shift+N` in the notes area: quick note, titled by its first line
- `Ctrl+N` in a sticky note: a new sticky note
- `Win+Alt+N` anywhere in Windows: a new sticky note, ready to type in (change it or switch it off
  in the settings; `Win+Shift+Alt+N` is the other choice)
- `F2`: rename the open note, or a color or category in the sidebar
- `Delete` on a note in the list: move it to the trash
- `Ctrl+click`, `Shift+click` on notes in the list: select several, `Ctrl+A` selects every note
  shown
- `Ctrl+P`: print the open note or save it as a PDF
- `Shift+F10` or the menu key: open the menu of a note, a color or a category
- `Ctrl+1` to `Ctrl+3`: show the level Private, Project or Team
- `Ctrl+Shift+S`: show or hide the sidebar
- `Ctrl+B`, `Ctrl+I`, `Ctrl+Shift+X`: bold, italic, strikethrough
- `Ctrl+Shift+8`, `Ctrl+Shift+9`: bulleted list, checklist item
- `Escape` in a sticky note: leave the editor and hide the format bar

Letter shortcuts follow the letter your keyboard layout types, so `Ctrl+B` is bold on Dvorak too.
`AltGr` never triggers a shortcut.

### Command line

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

- `--folder` takes an absolute path; for `new` and `open --shared` it must be a folder on this
  computer, not a network path.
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
  [hangar-notes-format](docs/wiki/pages/concepts/hangar-notes-format.md).
- **Shared notes:** encrypted in the repository, in `.hangar/notes` of the main worktree, as
  Hangar keeps them.
- **Hangar Note's own data:** colors, color names, categories, sticky note places, settings, the
  earlier versions of your notes and the trash of shared notes, on Windows under `%LOCALAPPDATA%\com.feoren.hangar-note`.

If another Hangar Note already writes the notes, or the folder cannot be locked, the notes open
read only and the app says so.

## Requirements

- **Operating system:** Windows 10 version 1809 or later, or Windows 11 (x64). macOS 13 or later
  and Linux x64 are planned.
- **WebView2:** part of Windows 11. On Windows 10, install the Microsoft Edge WebView2 Runtime if
  it is missing.
- **Hangar:** recommended. Hangar Note uses Hangar's notes folder, and the project level and the
  command line are made for Hangar.

## Build from source

You need [Git](https://git-scm.com), [Rust](https://rustup.rs) (stable, 1.90 or later),
[Node.js](https://nodejs.org) 22.13 or later on an LTS line (22, 24 or 26),
[pnpm](https://pnpm.io) 12 (the exact version is pinned in `package.json`) and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform (on Windows
the Microsoft C++ Build Tools and WebView2).

```sh
git clone https://github.com/feoren/hangar-note.git
cd hangar-note
pnpm install

# Run in development mode with hot reload
pnpm tauri dev

# Build your own installer
pnpm tauri build
```

On Windows the installer lands in `src-tauri/target/release/bundle/nsis/` and installs for your
user only.

**Keep your real notes out of development.** A debug build uses Hangar's real notes folder unless
the environment variable `HANGAR_NOTE_NOTES_ROOT` points it at another folder with Hangar's
layout. The value must be an absolute path on this computer: a relative path, a network share or a
device path is refused, and a folder inside Hangar's real notes folder is ignored, so the real
notes are used then. Release builds ignore the variable.

```sh
# Bash, zsh
HANGAR_NOTE_NOTES_ROOT=/absolute/path/to/test-notes pnpm tauri dev
```

```powershell
# PowerShell
$env:HANGAR_NOTE_NOTES_ROOT = "C:\absolute\path\to\test-notes"; pnpm tauri dev
```

**Check suite.** Everything must pass before a pull request is merged:

```sh
cargo fmt --manifest-path crates/hangar-note-core/Cargo.toml --check
cargo clippy --manifest-path crates/hangar-note-core/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path crates/hangar-note-core/Cargo.toml
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
pnpm format:check && pnpm lint && pnpm test && pnpm build
```

## Architecture

Hangar Note is a [Tauri 2](https://v2.tauri.app) app. The Rust backend owns every window, file,
the tray icon and the local channel; the React frontend only renders and calls the backend
commands its window is allowed to use.

- **Core** (`crates/hangar-note-core/src/`, no Tauri): Hangar's notes store (`notes.rs`), access
  and locking (`access.rs`), the notes service (`service.rs`), colors and sticky places
  (`meta.rs`), capture (`capture.rs`), the command line (`cli.rs`), the local channel
  (`channel/`), the watcher for outside changes (`watch.rs`), the Hangar Drive client (`drive/`)
  and the settings.
- **Backend** (`src-tauri/src/`): binds the core to Tauri: the commands (`commands.rs`), the
  windows (`windows.rs`), the tray icon (`tray.rs`) and the start (`lib.rs`).
- **Frontend** (`src/`): React 19, TypeScript in strict mode and Vite. One notes area
  (`useNotesArea.tsx`) with a layout per look (`HangarLayout.tsx`, `HangarNarrowLayout.tsx`,
  `PaperLayout.tsx`), the sticky note (`NoteWindow.tsx`), the CodeMirror 6 editor (`editor.ts`),
  all shortcuts in one module (`shortcuts.ts`) and all texts in one i18n module (`i18n.ts`), which
  reads them from [`i18n/`](i18n) (one JSON file per language, shared with the Rust core).
- **Decisions** are recorded as ADRs in [`docs/wiki`](docs/wiki/index.md):
  [0001 Foundation](docs/wiki/pages/decisions/0001-foundation.md),
  [0002 Taking over Hangar's notes](docs/wiki/pages/decisions/0002-hangar-notes-takeover.md),
  [0003 Version scheme](docs/wiki/pages/decisions/0003-version-scheme.md),
  [0004 Switchable looks](docs/wiki/pages/decisions/0004-switchable-looks.md) and
  [0005 Sharing the notes folder with Hangar](docs/wiki/pages/decisions/0005-shared-notes-folder.md).

**Versions** read `X.Y.Z-B`: major, minor, revision and build number, as in Hangar. The build
number is the commit count of the built state. The upcoming version and its changes are in
[`src/changelog.json`](src/changelog.json).

## Security

- **Least privilege for the window.** Each window may call only the backend commands granted to it.
  File access, save dialogs and the clipboard stay in the backend.
- **A strict Content Security Policy.** Scripts and styles come only from the app itself, with no
  inline scripts and no `eval`; frames, workers and remote connections are blocked. The windows
  can only navigate to the app's own pages.
- **A guarded local channel.** It listens on `127.0.0.1` only, on a random port, with a 32-byte
  token that changes on every start. The file that holds the token is readable by your user only.
  The app proves itself to a client before any content flows, and browser requests are refused.
- **No notes in logs.** A note's text never reaches a log. Storage errors are logged with the kind
  of file and the error number only, and the window shows a fixed error code as a plain sentence.
- **One network request, and you can turn it off.** Ten seconds after the start and then once a
  day (an hour later if it could not get through), Hangar Note asks `github.com` over HTTPS for
  `latest.json` of its latest release (GitHub redirects to its download host). GitHub sees your IP address, the time and the user
  agent `tauri-plugin-updater/<version>`; nothing about your notes is sent. Switch it off in
  _Settings > Updates > Look for updates automatically_; _Check for updates_ (in the settings or
  under _Help_) then asks only when you click. An update is installed only after its signature
  and the version it was signed for check out against the key built into the app.
- **Checked dependencies.** [`src-tauri/deny.toml`](src-tauri/deny.toml) keeps the license
  allowlist for every crate of the build and checks the RustSec advisories with `cargo deny`.

The channel and its checks are described in
[local-channel](docs/wiki/pages/syntheses/local-channel.md). Please report vulnerabilities
privately as described in [SECURITY.md](SECURITY.md), never in a public issue.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains the
check suite and the guidelines, and everyone taking part follows the
[Code of Conduct](CODE_OF_CONDUCT.md). Questions are welcome in the
[discussions](https://github.com/feoren/hangar-note/discussions).

Related projects: [Hangar](https://github.com/feoren/hangar), the desktop app for running AI coding
agents as a team, and [Hangar Server](https://github.com/feoren/hangar-server), the self-hosted
server for Hangar teams.

## Support

Hangar Note is made in spare time, without investors, ads or tracking. If it saves you time, you
can [buy me a coffee](https://buymeacoffee.com/feoren). Thank you!

## License

Hangar Note is licensed under the [MIT License](LICENSE). The logos of Hangar and Hangar
Backup are not part of that license, see the `NOTICE.md` beside each in [`src/assets/`](src/assets/).

It ships third-party libraries under their own licenses (MIT, Apache-2.0, BSD, ISC, MPL-2.0 and
others). [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists each with its version, license,
copyright and license text; the installer puts the same file beside the program, and the app
shows it under _Help > Third-party licenses_.
