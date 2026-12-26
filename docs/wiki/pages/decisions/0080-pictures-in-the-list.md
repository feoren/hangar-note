---
title: "ADR 0080: A picture in the list"
type: decision
status: accepted
superseded_by:
tags: [notes, images, list, performance, security]
sources: []
created: 2026-12-26
updated: 2026-12-26
---

# ADR 0080: A picture in the list

## Context
A note with a photo or a screenshot is recognized by it. The images are the files of
[[0038-images-in-notes]]: pasted by the person or brought by sync, so untrusted. The list must stay
smooth with 5,000 notes.

## Options
| Option | For | Against |
| --- | --- | --- |
| Rust draws a small thumbnail with the `image` crate, cached in the app data folder (chosen) | decoding in safe Rust with limits, same on every platform, rows stay light | adds the WebP and GIF decoders (`image-webp`, `gif`) |
| The window scales the full image down itself | no dependency | megabytes of Base64 and decoded pictures per row |
| Windows' own codecs, as for the text in images | no dependency | nothing on macOS and Linux |

## Decision
- A row names the first image link (`![…](assets/…)`, not in fenced code) within the first 16 KiB
  of its note, the part the list reads anyway. An image further down gives no picture.
- The row keeps a fixed place for it (40 px, 24 px in one-line rows, 48 px on a Paper card), so
  nothing moves when the picture arrives. A picture that cannot be read leaves the place empty.
- The window asks only for rows near the visible part, three at a time, with the note and the
  address. The backend draws one at a time. It checks the address like every image address
  (`images::read_in`: exact form, no links, hash, 10 MiB, 50 megapixels), refuses a decoded
  picture above 256 MiB and hands the same limit to the decoder. That limit is not a cap on the
  whole work: with the turned and the cut copy the peak lies above 256 MiB, which is why only one
  picture is drawn at once. Time is bounded by these limits; a running decode is not interrupted.
- A WebP is never asked how it is to be turned: `image-webp` allocates whatever length the file
  claims for its EXIF chunk, up to 4 GiB, and a failed allocation ends the process. A turned WebP
  therefore shows unturned in the list.
- The thumbnail is a 96 px square PNG of the middle, turned as the photo says, the first frame of a
  moving image. One file a note in `thumbnails/`, at most 600 (about 20 MiB), the oldest first out.
  A development notes folder gets a cache of its own, named after its path.
- It is removed at once when its note is deleted, locked or moved into the shared notes; a lock
  is not done while the file is still there. With the next list goes what another program deleted
  and the picture of an image taken out of or replaced in its note, also while the notes are read
  only. Each start removes whatever belongs to no listed note, half written files included, and
  switching the pictures off empties the folder. The writer checks under the removal's lock that
  the note is still there.
- The note's text is not read for a thumbnail: reading one note reconciles its whole scope under
  the store's lock (167 ms with 5,000 notes).
- Locked notes are never listed as such and team notes get no pictures: their images are not
  supported (ADR 0038) and nothing of them belongs in a cache. Search hits show none either.
- A switch "Small pictures in the list" under Appearance, on by default, also in the command
  search.

## Consequences
- Measured in a release build on Windows 11 with 5,000 notes that each link an image: listing
  takes 635 ms of which looking for the image is about 20 ms; a 12 megapixel PNG is drawn in
  57 ms and then read from the cache in 3 ms.
- The thumbnails are unencrypted copies of parts of private notes on this computer, like the
  images themselves.
