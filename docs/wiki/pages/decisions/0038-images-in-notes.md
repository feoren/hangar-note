---
title: "ADR 0038: Paste images into private notes"
type: decision
status: accepted
superseded_by:
tags: [notes, images, storage, editor, security]
sources: []
created: 2026-12-22
updated: 2026-12-22
---

# ADR 0038: Paste images into private notes

## Context
GitHub issue 1 asks for pasting an image into a note and seeing it there. The owner asked for it on
2026-12-22, which lifts the non-goal "images" of [[0001-foundation]] for this case. Notes are plain
Markdown in a folder shared with Hangar ([[0005-shared-notes-folder]]), at most 1 MiB each; the index
files take no extra field. Shared project notes are sealed files ([[0021-solo-vaults]]).

## Options

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A file per image in `<scope>/assets/`, named by its content hash, linked as `![](assets/<sha256>.<ext>)` (chosen) | plain Markdown, small notes, the same image is stored once, no index change | a second kind of file in the scope folder |
| The image as a `data:` address in the text | one file | a screenshot breaks the 1 MiB limit, unreadable text, heavy history |
| Images in Hangar Note's own data folder | Hangar's folder untouched | lost when the notes are synced or opened elsewhere |

## Decision
- Backend (core `images.rs`): accepts PNG, JPEG, GIF and WebP by their first bytes, never by a name or
  a claimed type; no SVG. At most 10 MiB. Written atomically under the scope lock, only while the
  notes are writable; an identical image is not written twice. `assets` must be a plain folder, a
  file a plain file: links are never followed.
- Only the exact form `assets/<64 lowercase hex>.<png|jpg|gif|webp>` is ever read. Every other image
  address keeps showing as its alternative text; nothing is loaded from the network.
- Commands with base64 (`data`), so the CSP (`img-src data:`) and the file system permissions stay as
  they are: `add_note_image`, `read_note_image` for the notes area, `add_sticky_image`,
  `read_sticky_image` for a sticky note, whose scope the backend takes from the window's label.
- The editor shows the image below its line, the preview and the print sheet in place of the link.
- Export writes the images a note names into `assets/` beside the chosen file.
- Shared notes: pasting an image says that images work in private notes only.

## Consequences
- Images are never deleted automatically: a note in the trash, an earlier version or Hangar may still
  name one. A cleanup is a decision of its own.
- Hangar lists only `.md` files directly in a scope (`is_note_file`, read 2026-12-22), so the folder
  does not disturb it; it shows the image's alternative text.
- Moving a private note into the shared notes leaves its images behind; the link stays in the text.
- A template or copied text carries the link only: used in another project, it shows "Image not
  available".
- A Markdown import does not bring exported images back: it imports no images.
- An export counts the images it could not put beside the file and says so.
- An image is shown only while its bytes still hash to its name and its size stays within 16384 pixels per
  side and 50 megapixels: a tiny file can otherwise need gigabytes to draw (security review M1, N1). An
  image edited in place therefore shows as not available.
- Export takes at most 500 images and 1 GiB along and never replaces a different file of that name.
- Bytes are kept as pasted, so a pasted photo file keeps its EXIF data, the place included.
- `assets/` has no limit on its total size. A folder swapped for a junction between the check and the
  write is a remaining risk that needs a local program with the person's own rights.
