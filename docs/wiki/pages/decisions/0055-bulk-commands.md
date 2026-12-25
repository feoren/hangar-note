---
title: "ADR 0055: One command for an action on many notes"
type: decision
status: accepted
superseded_by:
tags: [notes, performance, ui, accessibility]
sources: []
created: 2026-12-25
updated: 2026-12-25
---

# ADR 0055: One command for an action on many notes

## Context
ADR 0033 ran an action on the selection as one command per note. Each command reads and syncs its
scope (a `stat` per file), takes its own lock and writes its own files, so 500 notes in a folder of
2000 took tens of seconds, with nothing to show how far it was.

## Options
| Option | For | Against |
| --- | --- | --- |
| Keep the single commands, show progress | no new backend code | stays slow |
| One command for the whole selection | fewest writes | holds the folder's lock as long as it takes (Hangar writes there too), no progress without events |
| One command, fed in chunks of 50 (chosen) | progress between the calls, the lock is free in between | a few writes more |

## Decision
- **`change_notes`** (notes area only, at most 100 notes a call) does color, pin, category,
  archive, delete and restore. It answers `null` or an error code for each note, so the count of a
  partial failure, "Undo" and the stop at read only stay as ADR 0033 describes them.
- **One read and one write per file and call:** `meta.json`, `marks.json` and `categories.json`
  once, `folder.json` and `trash.json` once per scope under one lock hold.
- **Views first:** a note with a sticky window, or one on the desktop, is deleted or archived the
  single note's way: it saves and closes, and a window that cannot save keeps only its note back.
- **Order of writes for delete and restore:** the index a note moves into (`trash.json` for a
  delete, `folder.json` for a restore) is written before any file moves. A record or entry without
  a file is dropped by the next sync (notes-shared 1, ADR 0005), so after a crash no text is lost
  or doubled. The single commands move first and keep their order.
- **Records left behind:** a delete cut off by a crash leaves records without a file for notes
  that are still listed. A second record of one ID is skipped by every reader, the older one
  winning, and the note would come back under a new ID, without pin, categories and earlier
  versions. So both delete paths, before they add a record, drop the records without a file of the
  notes being deleted (only when the file is certainly not there, not when the look at it fails);
  records of other notes stay, their file may still be on its way. At the start a thread of its own
  drops the records without a file of listed notes. That reads two index files per scope with a
  trash and looks at a file only for a match.
- **Progress:** from 400 ms on, the selection bar says "150 of 500" in place of the count. A screen
  reader hears it at the start and at each quarter.

## Consequences
- A note keeps its ID through a crash as long as Hangar Note is the next to work on the trash.
  Limits: Hangar before 0.18.0 takes no lock on the folder, so running beside Hangar Note it may
  drop a trash record written ahead of its file (the ID is gone, the text is not); from 0.18.0 it
  reads and writes the trash under that lock. A delete in Hangar right after a crash, before Hangar
  Note has started again, still meets the case of two records for one ID.
- Limit: if another synchronisation program brings only `trash.json` while the note is still listed
  here, that looks like a cut-off delete; the record is removed and the ID can be lost, the text is
  not.
- A delete whose list cannot be written afterwards (disk full) counts as done: the files are in
  the trash, and the next sync drops the entries. A delete whose trash records cannot be written
  moves nothing, where the single delete would go on without a record.
- The list is loaded again once, after the last chunk, as before.

## Evidence
Own measurement, 2026-12-25, Windows 11, release build, core calls without IPC or window events,
500 of 2000 notes in General (ignored test, not kept). "Before" repeats what one command per note
did.

| Action | Before | After |
| --- | --- | --- |
| Color | 20.2 s | 1.4 s |
| Pin / unpin | 30.9 s / 4.0 s | 1.0 s / 0.1 s |
| Category add / remove | 20.7 s / 2.9 s | 0.7 s / 0.1 s |
| Archive / bring back | 65.8 s / 30.5 s | 0.8 s / 0.8 s |
| Delete / restore | 21.8 s / 27.2 s | 1.1 s / 1.9 s |

Unpinning and taking out of a category were quick already, as neither reads the scope.
