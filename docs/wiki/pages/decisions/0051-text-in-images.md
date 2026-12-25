---
title: "ADR 0051: Text in images"
type: decision
status: accepted
superseded_by:
tags: [images, search, ocr, windows, security, storage]
sources: ["[[windows-ocr-measurement]]"]
created: 2026-12-24
updated: 2026-12-25
---

# ADR 0051: Text in images

## Context
Notes hold pasted images ([[0038-images-in-notes]]), often screenshots. Their text was invisible to
the search and could not be taken out. The owner asked for both. Nothing may leave the computer,
the note must not change by itself, and images are content from elsewhere.

## Options
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Windows' engine, `Windows.Media.Ocr` (chosen) | on the device, languages of the system, only bindings of the `windows` crate already built | Windows only; quality is the system's |
| A shipped engine (Tesseract) | every platform | tens of MB with language data, a C++ build, a new supply chain |
| A web service | best quality | images would leave the computer: ruled out |

Text in the note itself (rejected): the note would change by itself and Hangar would see it.

## Decision
- **A process of its own** (core `ocr_child`): images are someone else's content and the decoder is
  native code. The program starts itself with `--hn-read-image-text`, handled at the very start of
  `main`, before single instance, data folder and settings; the image goes in on stdin, the text
  comes back on stdout (1 MiB at most). No window, a job object with 768 MiB of memory, ended after
  20 s, one at a time. A crash costs that image; so does a hang, after two tries.
- **The process is not a sandbox.** It runs as the person, with the same rights to files and the
  network as the app: no AppContainer, no restricted token, no lowered integrity level. The job
  only caps its memory and ends it. It keeps a decoder that crashes, hangs or eats memory away
  from the app; it does not contain code that an image would manage to run in a decoder. Against
  that stand Windows' updates of the decoders, the four formats accepted and the size checks. A
  sandbox would be a change of its own.
- **Engine** (`src-tauri/src/ocr.rs`): the person's profile languages, else the first installed OCR
  language. Without one nothing is read and the button says what is missing. The decoder is chosen
  by the format the bytes begin with, never by Windows; the size is checked from the header and
  again from the decoder. A side above `MaxImageDimension` is scaled down. It works without a
  package identity ([[windows-ocr-measurement]]). No `unsafe`.
- **Cache** (core `image_text`): `image-text.json` in Hangar Note's data folder, one entry per image
  content (the SHA-256 in its name), at most 20 000 bytes each and 8 MiB of text in all, written by
  read, modify, write under its lock; the memory the searches read is locked only for the swap.
  **A text lives as long as the image file:** entries of images no scope holds are dropped, only
  after a complete listing, also where no language is installed. Another engine language drops all.
- **Tidied** before it is kept or handed out: no blank lines, no invisible or control characters,
  no spaces between Chinese or Japanese characters.
- **Background:** one image at a time with a pause, 20 s after the start, after a paste or an
  outside change, else every ten minutes. The image is marked in the cache before it is read; a
  failed reading gives it up, and one that never came back (the app ended, or the time ran out,
  as it can over a standby) is tried once more. A
  file that cannot be read now is no failure. A full cache pauses the reading until an image goes.
- **Scope first:** a kept text is handed out only after the checked read of that scope
  ([[0038-images-in-notes]]), for the buttons and for the search.
- **Search:** a note that matches neither title nor text is matched by the text of an image it
  names; the hit says `fromImage`, its excerpt is the image's text. The notes area and the quick
  search mark it. **The local channel's `/search` leaves image text out**: its answers go to Hangar.
- **At the image** (`src/editorImageText.ts`): "Copy text" and "Put text into the note" (below the
  image's line, after the whole table for an image in one, escaped so it stays plain text, one
  undo step, not in a locked note). `read_note_image_text` for the notes area,
  `read_sticky_image_text` for a sticky note, whose folder comes from its window.
- **Team vaults:** shared notes take no images ([[0038-images-in-notes]]), so nothing of a vault
  reaches the cache. Should shared notes get images, their text must be recognized in memory on
  request only, never written to disk.

## Consequences
- The recognized text of private images lies in plain text in the data folder, as the notes do.
- Every image under `assets/` is read, also one only a note in the trash still names.
- An image is searched only once the background reached it.
- The preview and the print sheet have no buttons.
- Linux and macOS: not offered.

## Evidence
`image_text::tests`, `ocr_child::tests` (a stand-in that crashes, hangs or says too much),
`notes::tests::a_search_finds_a_note_by_the_text_of_its_image`,
`ocr::tests` (Windows: PNG, JPEG, GIF and WebP; skips the reading without a language, and WebP
when a reference file does not decode either: the Windows Server runner of the CI lists the WebP
decoder but failed to read the WebP test image, 2026-12-25), `src/editorImageText.test.ts`,
harness scene `images-text`.
