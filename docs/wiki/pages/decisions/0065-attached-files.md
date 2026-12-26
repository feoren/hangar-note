---
title: "ADR 0065: Files attached to private notes"
type: decision
status: accepted
superseded_by:
tags: [notes, files, storage, editor, security]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0065: Files attached to private notes

## Context
A person wants a PDF or another file right beside the note that talks about it. Notes are plain
Markdown in a folder shared with Hangar ([[0005-shared-notes-folder]]); images already lie in
`<scope>/assets/` ([[0038-paste-images]]). An attached file can be anything, a program included.

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A copy in `<scope>/files/<hash>/<name>`, linked as `[name](files/<hash>/<name>)` (chosen) | plain Markdown, the file keeps its name and extension, the same file is stored once | one more folder in the scope |
| The same folder as the images, named by hash | one folder | the name is lost for other programs and exports; the image rules would have to tell the two apart |
| Hangar Note's own data folder | Hangar's folder untouched | lost when the notes are copied, synced or opened elsewhere |
| A link to the original path | nothing copied | breaks when the file moves; paths in note texts would have to be trusted |

## Decision
- **Place.** `<scope>/files/<first 32 hex of SHA-256>/<cleaned name>`. Hangar lists only the
  Markdown files directly in a scope, so a subfolder does not disturb it, and contract notes-shared 1
  covers notes, the index and the lock only. Hangar Drive's profile for these folders does not list
  `assets/` or `files/`, so neither is synced by it.
- **Copying.** The source is opened and copied, never moved or changed. Symlinks and junctions are
  refused as sources. At most 100 MiB. Written to a temporary file and renamed under the scope lock,
  off the window's thread. A copy that is already there with other bytes was edited by the person
  and is never replaced; the new copy gets the next free name (`plan (2).pdf`). A dropped file
  arrives as bytes; a chosen one is read by the backend. The
  mark "from the internet" of a chosen file is copied; a dropped file always gets it, since its
  origin is unknown.
- **In the editor** the card stands in place of the link; with the cursor in the line the Markdown
  shows, as for links. A card is drawn only for an address written literally, also in angle
  brackets; the lock and the move to shared notes also read entities and backslash escapes, so a
  disguised link cannot slip past them.
- **Dropping.** The window refuses every file drag except over a note editor that takes files and
  is not read only; the page never navigates. Tauri's own drop handler is off in every window.
  Dropped and chosen files go on lines of their own, behind a table or code block they were
  dropped on. `Delete` or `Backspace` on a focused card removes its link.
- **Addresses.** The text never carries a path. `files/<32 hex>/<name>` is parsed strictly (no
  separator, no colon, no leading dot) and resolved inside the note's scope only; a click opens
  a file only while its content still matches the hash in its address (see A changed file).
- **Opening.** An allow list of document, picture, audio and video types opens with the standard
  program; everything else, including programs, scripts, shortcuts, HTML and office files with
  macros, is only shown in its folder. The card shows the name from the address, never the link's
  label. No command line is built; the path goes to the system's open call as one value.
- **A changed file.** Editing an attachment is ordinary. A click on a file whose bytes no longer
  hash to its address opens nothing, no folder either: the window says that it was changed and
  offers "Open anyway" and "Show in folder". "Open anyway" is its own wish of the command and opens
  allow-listed types only. A file another program holds open for writing is said so in its own
  sentence, with the folder reachable. The hash guards against a file that was swapped or damaged
  by something that writes only that file, such as a sync; it is no protection against someone who
  may write the notes folder, who can as well add a new file and edit the note. What protects there
  is the allow list. On Windows the file is held against writing, renaming and deleting from the
  check until it was handed to its program. A program that rewrites a file may drop its "from the
  internet" mark; "Open anyway" does not set it again.
- **Life cycle.** Trash, restore, earlier versions, moves and templates keep working because the
  link is text and the file stays. Export copies the files beside the exported note and never
  replaces one. Printing draws the card. Like images, attached files are never deleted: there is no
  cleanup mechanism, and an earlier version may still name one.
- **Locked and shared notes.** No unencrypted file may stand beside an encrypted note, and sealed
  attachments are not built. Both take none; a drop or paste says why. A note that names a file
  cannot be locked or moved to shared notes. Files named only by earlier versions stay in the folder
  after locking and are counted in the lock's result, as images are.

## Consequences
- A scope grows with what is attached; nothing shrinks it.
- Importing exported Markdown brings back neither images nor files; the import leaves a
  `files/<hash>/` folder alone, so an attached `.md` file does not become a note.
- Sealed attachments for locked and shared notes would be a format of their own and another ADR.
