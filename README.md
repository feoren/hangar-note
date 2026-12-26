<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="Hangar Note logo" width="96" height="96">
</p>

<h1 align="center">Hangar Note</h1>

<p align="center">
  <strong>Simple, fast notes for your projects and your desktop.</strong><br>
  Free, open source and stored on your own computer.
</p>

<p align="center">
  <a href="https://github.com/feoren/hangar-note/releases/latest"><strong>Download for Windows</strong></a> ·
  <a href="#get-started">Get started</a> ·
  <a href="docs/guide.md">User guide</a> ·
  <a href="https://hangar.feoren.com">Website</a>
</p>

<p align="center">
  <a href="https://github.com/feoren/hangar-note/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/feoren/hangar-note?label=release"></a>
  <img alt="Platform: Windows 10 and 11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D4">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Status: beta" src="https://img.shields.io/badge/status-beta-orange">
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-light.png">
  <img alt="The Hangar Note window: the sidebar with categories and colors, the list of notes grouped by date, some with a symbol or a small picture, and a release checklist open beside it" src="docs/images/hangar-note-dark.png">
</picture>

Hangar Note is a notes app for Windows. Write a note, tick off a list, put it on your desktop. There
is no account and no save button.

It is made to work with [Hangar](https://github.com/feoren/hangar), the app for running AI coding
agents: both show the same notes, and nothing has to be imported.

## What you can do

<table>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-side-by-side-light.png">
        <img alt="Three notes side by side in one window: Trip to the coast large on the left with a map of the route, framed as the note in use, Trip budget with calculated sums at the top right and Packing list with its tasks below it, each head in its own color; the list of notes stands beside them" src="docs/images/hangar-note-side-by-side-dark.png">
      </picture>
      <br><strong>Notes side by side</strong><br>
      Keep up to four notes open at once. Drag a note to the edge, or <code>Alt+click</code> it in the list.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-sticky-light.png">
        <img alt="Two sticky notes docked to the right edge of the desktop, beside a program window" src="docs/images/hangar-note-sticky-dark.png">
      </picture>
      <br><strong>Sticky notes on your desktop</strong><br>
      Put any note on the desktop with one click. It stays beside your work, docks into place and is still there after a restart.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-ask-light.png">
        <img alt="The page Ask your notes: the question What do we still have to do before the release, the answer with small numbers, and below it the notes it comes from, Release checklist with the text that was sent, shown at its done and open tasks, Deploy steps and Weekly sync; the model is qwen3:8b on this computer" src="docs/images/hangar-note-ask-dark.png">
      </picture>
      <br><strong>Ask all your notes</strong><br>
      Ask a question and get an answer from your private notes, with the notes it comes from. <a href="docs/guide.md#ask-your-notes">It works through Hangar</a>, also with a model on your own computer.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-chat-light.png">
        <img alt="The note Weekly sync with the AI chat at its foot: two old lines struck through, two new tasks marked below them, and the buttons Keep and Discard" src="docs/images/hangar-note-chat-dark.png">
      </picture>
      <br><strong>An AI that writes in your note</strong><br>
      Ask for a change and watch it appear in the note. You keep it or discard it. <a href="docs/guide.md#chat-with-an-ai-in-a-note">The chat works through Hangar</a>, also with a model on your own computer.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-models-light.png">
        <img alt="The window for choosing the model of the AI chat: a search, then the models under their providers Ollama and Claude, each provider with the place your text goes to; Claude Sonnet is chosen, and below it the thoroughness stands on Medium between Low and Maximum" src="docs/images/hangar-note-models-dark.png">
      </picture>
      <br><strong>The model you want</strong><br>
      Choose from every model Hangar offers, by provider or with the search, and how thoroughly it works. The full choice needs Hangar 0.25.0 or later.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-task-board-light.png">
        <img alt="The note Kitchen renovation as a board with the columns To do, In progress and Done: the cards Order the worktop and Book the electrician carry a date, and Choose the tiles holds two smaller tasks, one of them ticked" src="docs/images/hangar-note-task-board-dark.png">
      </picture>
      <br><strong>Your tasks as a board</strong><br>
      See the tasks of a note as cards and drag them from <em>To do</em> to <em>Done</em>. The note itself stays plain text.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-calendar-light.png">
        <img alt="The calendar for December 2026 with short tasks on their days, today marked and one overdue task in red; small signs mark the days that have a note, and below the month stand the three tasks of today, one of them weekly" src="docs/images/hangar-note-calendar-dark.png">
      </picture>
      <br><strong>Today and the calendar</strong><br>
      <em>Today</em> gathers what is due, the calendar shows the whole month. Give a task a date, a time or a repeat with <code>@</code>, and drag it to another day when plans change.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-locked-light.png">
        <img alt="The locked notes after unlocking: four notes in a list, each with its color and a small lock, the button Lock now above them, and the note Router at home open in blue with a lock beside its title" src="docs/images/hangar-note-locked-dark.png">
      </picture>
      <br><strong>Locked notes</strong><br>
      Lock private notes with a code or Windows Hello. Unlocked, they look like all your other notes, only with a small lock. After 5 minutes without input they lock themselves. Keep the code safe: <a href="docs/guide.md#locked-notes">without it and Hello, the notes are lost</a>.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-files-light.png">
        <img alt="The note Kitchen renovation with a box marked Important, four attached files as small cards, two PDFs, a spreadsheet and a picture, each with its type and size, and the tasks below them" src="docs/images/hangar-note-files-dark.png">
      </picture>
      <br><strong>Files on your notes</strong><br>
      Drop a PDF, a table or any other file into a private note. A copy stays with your notes on your computer. Documents and pictures open with one click.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-find-replace-light.png">
        <img alt="The note Release checklist with the bar for find and replace at its top: release is searched, 2 of 4 matches, launch stands in the field for the new text beside the buttons Replace and Replace all, and every match in the note is marked" src="docs/images/hangar-note-find-replace-dark.png">
      </picture>
      <br><strong>Find and replace</strong><br>
      <code>Ctrl+F</code> finds every match in the open note, <code>Ctrl+H</code> replaces one or all of them. A single undo takes it all back.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-paper-light.png">
        <img alt="The Paper look: ten notes as colored cards on a board, some with a symbol before the title and three with a small picture, with the choice of Fixed, Snap and Free at the top" src="docs/images/hangar-note-paper-dark.png">
      </picture>
      <br><strong>Cards where you want them</strong><br>
      The Paper look shows notes as cards on a board. Choose how they move: <em>Fixed</em>, <em>Snap</em> to a grid, or <em>Free</em>.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-shared-light.png">
        <img alt="A project folder with four private notes and, below them, three shared notes in the repository; the private note Bug triage is open" src="docs/images/hangar-note-shared-dark.png">
      </picture>
      <br><strong>Encrypted project notes</strong><br>
      Keep notes inside a Git repository, encrypted and readable only by you or your team.
    </td>
  </tr>
</table>

**And also:**

- **Tasks that remind you.** Type "tomorrow 2 pm dentist" and press `Tab`: it becomes a task with a due
  date. Windows notifies you while Hangar Note runs, and one list holds all open tasks.
- **Notes from anywhere.** `Win+Alt+F` searches from any program. A part of the screen becomes a note,
  and a key you choose adds copied text to your inbox note.
- **Tables, boxes and more with `/`.** Insert a table, a task or a box for a tip or a warning.
- **Sums in your text.** End a sum with `=` and its result appears behind it.
- **Images and the text in them.** Paste a picture with `Ctrl+V`. The search finds the text in it,
  which is read on your PC.
- **Links between notes.** When the title of another note appears in your text, one key turns it into
  a link. Point at a link to see how that note begins.
- **Text snippets.** Type `;` and a short key of your own, and your text is there.
- **Split and merge.** Move a section into a note of its own, or make one note of several.
- **Put away and clean up.** Let a note come back tomorrow or on a day you choose. _Clean up_ finds
  empty, duplicate and long unopened notes.
- **Long notes.** An outline beside the text, sections that fold, and `F11` for nothing but the note.
- **Sticky notes for what you are doing.** Put several into one window as tabs, show one only with a
  certain program, or save them all as a desktop set.
- **Many notes at once.** Select notes with `Ctrl+click` or `Shift+click`, then color, file, archive or
  delete them together.
- **Make it yours.** Twelve color themes, up to 24 colors of your own and a symbol for each note.
- **Dictation.** Turn it on in the settings, hold a key and speak. The recognition runs on your PC only.

There are also code blocks, templates, categories, saved searches, a note for each day or Git branch,
earlier versions, an archive, a trash with undo, printing and PDF, import from Markdown and Windows
Sticky Notes, a choice of fonts and text sizes, and twelve languages. The
[user guide](docs/guide.md) explains every feature.

## Get started

1. **Download** `Hangar-Note_<version>_x64-setup.exe` from the
   [latest release](https://github.com/feoren/hangar-note/releases/latest).
2. **Install.** Open the file. Windows may show a warning, because the installer is
   [not signed yet](#is-the-installer-safe): choose _More info_, then _Run anyway_.
3. **Write.** Press `Ctrl+Shift+N` and start typing. Your note is saved as you type.
4. **Sort.** Create a category with the plus in the sidebar and drag the note onto it.
5. **Keep it in sight.** Choose _To the desktop_, and the note becomes a sticky note.

You need Windows 10 (version 1809 or later) or Windows 11, 64-bit. Windows 11 has everything it
needs; on Windows 10 the installer downloads Microsoft's WebView2 if it is missing. Dictation also
needs a processor with AVX2 (most PCs since 2014).

## Shortcuts worth knowing

| Press              | To                                    |
| ------------------ | ------------------------------------- |
| `Win+Alt+N`        | start a sticky note from any program  |
| `Win+Alt+F`        | search your notes from any program    |
| `Win+Alt+V`        | turn the copied text into a note      |
| `Ctrl+Shift+N`     | start a note in Hangar Note           |
| `Ctrl+F`, `Ctrl+H` | find and replace in the open note     |
| `Ctrl+B`, `Ctrl+I` | make text bold or italic              |
| `Ctrl+Shift+9`     | turn a line into a checklist item     |
| `Ctrl+K`           | find any command by typing            |
| `/`                | insert a table, a task, a box or more |
| `Alt+click`        | open a note of the list beside others |
| `F11`              | show only the open note               |
| `Ctrl+Tab`         | go to the next tab of a sticky note   |
| `Ctrl+Shift+A`     | open the AI chat, with Hangar         |
| `F2`               | rename a note                         |
| `Ctrl` and wheel   | make the text larger or smaller       |
| `Ctrl+P`           | print a note or save it as a PDF      |

You can change or switch off the `Win+Alt` keys in the settings.
[All shortcuts](docs/guide.md#keyboard-shortcuts)

## Better together with Hangar

- **The same notes in both apps.** A change in one shows up in the other within about a second, and
  neither overwrites the other's text.
- **Chat with an AI in a note.** Hangar runs the model you choose, on your computer or in the cloud.
- **Send a note to an agent.** _Send to Hangar_ hands a note to a running agent session, where you
  decide when to paste it.
- **Sync if you want it.** [Hangar Drive](https://github.com/feoren/hangar-drive) keeps your notes the
  same on all your computers, through your own server.

[More about working with Hangar](docs/guide.md#working-with-hangar)

## Questions and answers

### Do I need Hangar?

No, Hangar Note runs on its own. Only the AI chat and _Ask your notes_ need Hangar. Project folders,
team notes and sending notes to agents are made for use with it.

### Where are my notes?

On your computer, as plain Markdown files you can open with any editor. Locked notes and shared
project notes are encrypted. [The exact folders](docs/guide.md#where-your-notes-live)

### Does Hangar Note send anything to the internet?

Once a day it asks GitHub whether there is a new version; you can switch that off in the settings.
If you turn on dictation (it needs a processor with AVX2), it downloads a speech model once, after
you agree; your voice never leaves your PC. The AI chat in a note works through Hangar: only if you
choose a model in the cloud or on another computer, and agree, do the note, your question and the
earlier chat go there. The chat never does that with a shared note, and locked notes have no chat.

_Ask your notes_ works through Hangar too. It picks the matching passages on your computer. For a model
in the cloud or on another computer you see every passage first, and nothing goes there before you
press _Send_; then they go there with your question and the earlier ones of the same conversation.
Locked notes and shared or team notes never go along, nor do images or the content of attached files.
The files you attach stay on your computer.

_Send to Hangar_ hands a note to Hangar when you ask. If you use Hangar Drive, that app syncs your
notes to your own server. [More about security](docs/development.md#security)

### Is the installer safe?

It is not code-signed yet, so Windows does not know it. To be sure that you have the original file,
compare its checksum with `SHA256SUMS.txt` from the same release:

```powershell
Get-FileHash .\Hangar-Note_<version>_x64-setup.exe
```

You can also [build it yourself](docs/development.md#build-from-source).

### Is there a version for macOS or Linux?

Not yet. macOS 13 or later and Linux x64 are planned, as are signed installers.

## The Hangar family

Hangar is at the center, alongside apps for notes, files and backups and a server of your own for
teams. Hangar, Hangar Note, Hangar Drive and Hangar Backup are open source (MIT); Hangar Server is
source-available (Elastic License 2.0). All of them are in beta.

| App                                                          | What it does                                                                                     | Runs on                                 |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | --------------------------------------- |
| **[Hangar](https://github.com/feoren/hangar)**               | Run AI coding agents in parallel and as a team, all in one window                                | Windows, Linux                          |
| **Hangar Note**                                              | Notes for your projects and your desktop                                                         | Windows                                 |
| **[Hangar Drive](https://github.com/feoren/hangar-drive)**   | Keeps your folders the same on all your computers, end-to-end encrypted, through your own server | Windows                                 |
| **[Hangar Backup](https://github.com/feoren/hangar-backup)** | Backs up your computers to your own server                                                       | Windows, Linux, macOS; server in Docker |
| **[Hangar Server](https://github.com/feoren/hangar-server)** | Your team's own server, end-to-end encrypted. Free for one person, teams need a license          | Linux                                   |

## Help and contribute

- **A question?** Ask in the [discussions](https://github.com/feoren/hangar-note/discussions).
- **A bug or an idea?** Open an [issue](https://github.com/feoren/hangar-note/issues).
- **A security problem?** Please report it privately, see [SECURITY.md](SECURITY.md).
- **Want to help build it?** Start with [CONTRIBUTING.md](CONTRIBUTING.md) and the
  [development guide](docs/development.md). Everyone follows the
  [Code of Conduct](CODE_OF_CONDUCT.md).

Hangar Note is made in spare time, without investors, ads or tracking. If it helps you, you can
[buy me a coffee](https://buymeacoffee.com/feoren). Thank you!

## License

Hangar Note is licensed under the [MIT License](LICENSE). The logos of Hangar and Hangar
Backup are not part of that license, see the `NOTICE.md` beside each in [`src/assets/`](src/assets/).

It ships third-party libraries under their own licenses (MIT, Apache-2.0, BSD, ISC, MPL-2.0 and
others). [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists each with its version, license,
copyright and license text; the installer puts the same file beside the program, and the app
shows it under _Help > Third-party licenses_.
