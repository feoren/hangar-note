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

## Addendum 2026-12-22: size of an image, scaling down on paste
The owner asked for resizable images and for very large ones to be fitted instead of refused.

**Width in the text.** `![Name|400](assets/...)`, the form Obsidian uses, so the size travels with the
note and the same image can have two sizes. Only a whole number from 40 to 4000 without leading zeros at
the very end of the alternative text counts, in CSS pixels; anything else is part of the name. A bar
escaped as `\|` counts too, since a table needs it, and the editor writes it that way there. The width
is never shown as text: `splitWidth` (`src/imageWidth.ts`) and `shown_name` (`images.rs`) hold the same
rule, both tested with `src/withoutImages.cases.json`. An image in a chosen width has no height limit on
screen; the width of the text and the image's own width stay the upper bounds. On paper an image is at
most one page high.

**The handle** (`src/editorImageSize.ts`) stands in the lower right corner while the image is pointed at,
clicked or focused, in the editor alone and never in a locked note. A drag changes only the drawing and
writes the text once at the end, as one undo step. The link's place is kept in a state field that moves
with the text and is lost when the link changes or another note is loaded, so a size never reaches
another image. It is a slider for assistive technology: arrow keys, Enter or leaving it to keep, Escape
to take back, Delete or a double-click for the automatic size.

**Scaling down** (`src/imageShrink.ts`). The backend's limits are a security rule and stay as they are;
the window fits the image before it is stored. An image within the limits keeps its bytes. A larger PNG or
WebP is encoded as PNG, or where that stays over 10 MiB as JPEG (on white) or WebP (when something shows
through), then with fewer pixels until it fits; a JPEG stays a JPEG. The target is at most 16383 px a
side, the limit of WebP. The source is limited to 100 MiB, 120 megapixels and 65535 px a side, read from
the file's head before anything is decoded: 120 megapixels are 480 MB decoded for a moment, plus the canvas
and the browser's own work, enough for a phone's 108 megapixels. Images are scaled down one at a time
over all pastes, so a held Ctrl+V does not fill the memory. A PNG whose picture data does not start
within the first 4 MiB counts as moving. Beyond that, and for an image that moves (GIF, animated WebP or PNG), which would
lose all but its first picture, the refusal stays. Encoding anew drops the metadata of the file, such as
the place a photo was taken. No change to the CSP or the permissions.
