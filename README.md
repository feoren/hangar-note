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
  <img alt="The Hangar Note window: the sidebar with categories and colors, the list of notes, and a release checklist open beside it with line numbers" src="docs/images/hangar-note-dark.png">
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
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-sticky-light.png">
        <img alt="Two sticky notes docked to the right edge of the desktop, beside a program window" src="docs/images/hangar-note-sticky-dark.png">
      </picture>
      <br><strong>Sticky notes on your desktop</strong><br>
      Put any note on the desktop with one click. It stays beside your work, docks into place and is still there after a restart.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-paper-light.png">
        <img alt="The Paper look: ten notes as colored cards lying freely on a board, with the choice of Fixed, Snap and Free at the top" src="docs/images/hangar-note-paper-dark.png">
      </picture>
      <br><strong>Cards where you want them</strong><br>
      The Paper look shows notes as cards on a board. Choose how they move: <em>Fixed</em>, <em>Snap</em> to a grid, or <em>Free</em>.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-images-light.png">
        <img alt="A travel note with a map of the route below its text and the handle for resizing in the map's lower right corner" src="docs/images/hangar-note-images-dark.png">
      </picture>
      <br><strong>Images in your notes</strong><br>
      Copy a picture and press <code>Ctrl+V</code> in a private note. Drag its lower right corner to change the size.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-format-bar-light.png">
        <img alt="A note with selected bold text and the format bar above it, the button for bold pressed" src="docs/images/hangar-note-format-bar-dark.png">
      </picture>
      <br><strong>Formatting where you write</strong><br>
      Select text and a small bar appears above it. Markdown marks show only in the line you are editing.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-colors-light.png">
        <img alt="The color picker with a sample note in light and dark, sliders for hue and strength, and the hex value" src="docs/images/hangar-note-colors-dark.png">
      </picture>
      <br><strong>Your own colors</strong><br>
      Choose from 16 colors or add up to 24 of your own. The picker shows how a note looks in light and dark.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-tasks-light.png">
        <img alt="The list of open tasks, grouped by due date from overdue to no date" src="docs/images/hangar-note-tasks-dark.png">
      </picture>
      <br><strong>Every open task in one list</strong><br>
      Tick off tasks without opening a note. Due dates sort them into overdue, today, this week and later.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-search-light.png">
        <img alt="The quick search with the word deploy typed and three notes found, the first one chosen" src="docs/images/hangar-note-search-dark.png">
      </picture>
      <br><strong>One search for everything</strong><br>
      Press <code>Win+Alt+F</code> in any program, type a word and press <code>Enter</code>. The note is open.
    </td>
    <td width="50%" valign="top">
      <picture>
        <source media="(prefers-color-scheme: light)" srcset="docs/images/hangar-note-shared-light.png">
        <img alt="A project folder with four private notes and, below them, three shared notes in the repository" src="docs/images/hangar-note-shared-dark.png">
      </picture>
      <br><strong>Encrypted project notes</strong><br>
      Keep notes inside a Git repository, encrypted and readable only by you or your team.
    </td>
  </tr>
</table>

**And also:** links between notes, code blocks, templates, categories, a note for each day or Git
branch, earlier versions, an archive, a trash with undo, printing and PDF, import from Markdown and
Windows Sticky Notes, a choice of fonts and text sizes, light and dark mode, and twelve languages.
The [user guide](docs/guide.md) explains every feature.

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

| Press              | To                                   |
| ------------------ | ------------------------------------ |
| `Win+Alt+N`        | start a sticky note from any program |
| `Win+Alt+F`        | search your notes from any program   |
| `Win+Alt+V`        | turn the copied text into a note     |
| `Ctrl+Shift+N`     | start a note in Hangar Note          |
| `Ctrl+B`, `Ctrl+I` | make text bold or italic             |
| `Ctrl+Shift+9`     | turn a line into a checklist item    |
| `Ctrl+K`           | link to another note                 |
| `F2`               | rename a note                        |
| `Ctrl` and wheel   | make the text larger or smaller      |
| `Ctrl+P`           | print a note or save it as a PDF     |

You can change or switch off the `Win+Alt` keys in the settings.
[All shortcuts](docs/guide.md#keyboard-shortcuts)

## Better together with Hangar

- **The same notes in both apps.** A change in one shows up in the other within about a second, and
  neither overwrites the other's text.
- **Send a note to an agent.** _Send to Hangar_ hands a note to a running agent session, where you
  decide when to paste it.
- **Sync if you want it.** [Hangar Drive](https://github.com/feoren/hangar-drive) keeps your notes the
  same on all your computers, through your own server.

[More about working with Hangar](docs/guide.md#working-with-hangar)

## Questions and answers

### Do I need Hangar?

No, Hangar Note runs on its own. Project folders, team notes and sending notes to agents are made for
use with Hangar.

### Where are my notes?

On your computer, as plain Markdown files you can open with any editor.
[The exact folders](docs/guide.md#where-your-notes-live)

### Does Hangar Note send anything to the internet?

Once a day it asks GitHub whether there is a new version; you can switch that off in the settings.
If you turn on dictation (it needs a processor with AVX2), it downloads a speech model once, after
you agree; your voice never leaves your PC. The AI chat in a note works through Hangar: only if you
choose a model in the cloud or on another computer, and agree, do the note, your question and the
earlier chat go there. The chat never does that with a shared note, and locked notes have no chat.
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
source-available (Elastic License 2.0). Hangar Backup is at an early stage of development with no
release yet; the others are in beta.

| App                                                          | What it does                                                                                     | Runs on                                 |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | --------------------------------------- |
| **[Hangar](https://github.com/feoren/hangar)**               | Run AI coding agents in parallel and as a team, all in one window                                | Windows, Linux                          |
| **Hangar Note**                                              | Notes for your projects and your desktop                                                         | Windows                                 |
| **[Hangar Drive](https://github.com/feoren/hangar-drive)**   | Keeps your folders the same on all your computers, end-to-end encrypted, through your own server | Windows                                 |
| **[Hangar Backup](https://github.com/feoren/hangar-backup)** | Backs up your computers to your own server (early development, no release yet)                   | Windows, Linux, macOS; server in Docker |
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
