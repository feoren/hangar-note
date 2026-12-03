---
title: "ADR 0027: One note per Git branch"
type: decision
status: accepted
superseded_by:
tags: [notes, projects, git, ui, security, templates]
sources: []
created: 2026-12-03
updated: 2026-12-03
---

# ADR 0027: One note per Git branch

## Context
A developer works in one branch at a time and wants one place for that branch's thoughts: what
is open, what was tried, what the review said. Hangar Note already has the model for "one note
per something, found again with one click": the note of the day ([[0015-pin-today-templates]],
`find_today`, `record_today`, `create_today`, `openToday`). The project's folder is the folder of
a Git repository in most cases, and Hangar reads the branch of a folder from its git files without
a process (Hangar's `git.rs`: `parse_head`, `find_git_dir`).

Constraints: the project folder and whatever its `.git` names are untrusted (a cloned repository
can carry any `.git` file); no Git process; Hangar Note's own data only by a read, modify, write
under its lock ([[0005-shared-notes-folder]]); a note is made through `NotesStore::create_note`
with the scope's 5000 notes limit; few controls.

## Options

### Where the branch is read

| Option | For | Against |
| --- | --- | --- |
| Parse `.git`, `HEAD` and `commondir` in the core (`branch.rs`) | no process, no PATH, no Git needed; the same caps and link rules as the shared notes' Git checks (`vault::git`) | git's file formats: loose `HEAD` only, the reftable format is not read |
| `git symbolic-ref --short HEAD` | every format git knows | a process per focus change, Git must be installed, a hook or config of the repository runs in a process this app started |
| Ask Hangar over the local channel | Hangar knows its sessions' branches | only while Hangar runs, and only for folders Hangar has open |

### How a note belongs to a branch

| Option | For | Against |
| --- | --- | --- |
| A record in `marks.json` (repository, branch) to (scope, note), title as fallback | survives a rename of the note; the same model as the note of the day; worktrees share it | one more map in `marks.json`, bounded |
| The title alone | no record | a renamed note is lost, two notes with the branch's title are ambiguous |
| A front matter line in the note | travels with the file | changes the note's text, which belongs to the person and to Hangar ([[0005-shared-notes-folder]]) |

### Title

| Option | For | Against |
| --- | --- | --- |
| The branch name as it is (`feature/login`) | the same in every language; matches a note made by hand or in Hangar with that title; short in the list | none found |
| A localized prefix ("Branch: feature/login") | says what the note is | the title changes with the language, so the fallback by title breaks; longer rows |

### Where the command stands

| Place | Decision | Reason |
| --- | --- | --- |
| The notes area's list head, beside the calendar, at the Project level | yes | the project is the branch's context; shown only while its folder has a branch checked out |
| The app menu's File group | yes | the same command for the keyboard; shown only with a branch, from any level (it goes to the Project level) |
| Tray and jump list | no | they have no project: which repository's branch they would mean is unclear |
| CLI (`hangar-note branch`) | no | it would extend the contract with Hangar and needs a folder argument; Hangar can send the folder already (`showProject`) |
| A shortcut | no | Ctrl+letter alone belongs to text; the list head and the menu are enough for a command used a few times a day |

## Decision

### Reading the branch (`crates/hangar-note-core/src/branch.rs`)
- `read_head(folder)` gives `Head::{NoRepository, Unreadable, Detached, Branch}`. The folder must
  be absolute, local by its text (`vault::git::is_remote`) and once resolved
  (`vault::git::really_remote`: `fs::canonicalize`, then the prefix; the check `check_folder` makes
  before git runs, now one helper for both), and an existing folder; a gone folder is
  `NoRepository`, so the branch of a repository further up is never taken for it.
- From the folder upwards: `.git` read with `symlink_metadata`. A link or junction is
  `Unreadable`; a folder is the git folder; a file is read capped (`fsio::read_capped`,
  `MAX_FILE_BYTES` 4096, one line of UTF-8, `pointer_text`) and must say `gitdir: <path>`, joined
  lexically to the `.git` file's folder. The result must be absolute (`C:foo`, relative to a
  drive's current folder, is refused), allowed by `vault::git::gitdir_allowed` (a local folder
  never leads to a share or device by its text), a plain folder (`fsio::is_regular_dir`) and not
  remote once resolved (`really_remote`).
- A `.git` at the root of a drive (or of the file system) counts only when the project folder is
  that root. Any local account can create `C:\.git`; git guards against that by the folder's owner
  (`safe.directory`, CVE-2022-24765), which a read of files cannot check, so the walk stops below
  the root instead.
- `HEAD`, `commondir` and a worktree's `gitdir` are opened with `fsio::open_regular` (no link or
  reparse point followed, checked on the handle) and capped the same way.
- `HEAD`: `ref: refs/heads/<name>` with a valid name is `Branch`; another `ref: refs/...` or a
  40 or 64 hex object name is `Detached`; anything else is `Unreadable`. The reftable format
  writes `ref: refs/heads/.invalid`, which `valid_branch` refuses, so such a repository offers no
  branch note.

  > [!question] Unverified
  > The exact `HEAD` content of a reftable repository, taken from git's documentation of
  > `extensions.refStorage`, not measured here. Whatever it is, a `HEAD` that names no valid
  > branch offers no note; a reftable repository at worst shows no button.

- `valid_branch`: the subset of `git check-ref-format` that matters here: not empty, at most
  `MAX_BRANCH_BYTES` 250 bytes, not `@`, not starting with `-`, not ending with `.`, no `..` and
  no `@{`, no control or title control character, no space or `~^:?*[\`, and every part between
  slashes not empty (so no `//` and no slash at either end), not starting with `.` and not ending
  with `.lock`. `branch_title` drops invisible characters, cuts at 200 characters with "…" and checks the
  result with `validate_title`; the file stem follows the store's rule (`/` becomes `_`, at most
  80 characters).
- The repository's key is 32 hex of SHA-256 over a path's `normalize_path` (`repository_key`):
  - a `.git` folder: the folder itself (a `commondir` in it is ignored: git writes one only into a
    linked worktree's git folder);
  - a `.git` file whose git folder is a linked worktree as git lays it out: `commondir` names
    `<common>`, the git folder is lexically `<common>/worktrees/<name>`, and its `gitdir` file
    names this very `.git` file back. Then the key is `<common>`'s, so every worktree of the
    repository shares the main checkout's key;
  - any other `.git` file (a submodule, whose git folder is `<super>/.git/modules/<name>` without
    `commondir`; `git init --separate-git-dir`; a crafted one): the `.git` file's own path. Security
    review N4: a folder whose `.git` file names another repository's git folder, or a worktree git
    folder of someone else, or a git folder of its own whose `commondir` points at another
    repository, would otherwise take that repository's key and find, or record over, its branch
    notes. Keying such a checkout by its own `.git` file costs nothing real: a submodule and a
    separate git folder still have one stable key each.

**Why `gitdir:` has no folder fence.** Git allows any local folder there: a submodule's git
folder lies in the superproject's `.git/modules`, a linked worktree's in the main repository's
`.git/worktrees`, and `git worktree add` puts the worktree anywhere. A fence around the project
would break real repositories. What a crafted `.git` file can make this read is a plain file named
`HEAD` or `commondir`, at most 4096 bytes, in another local folder; only a valid branch name comes
out, shown in this program's own window, and nothing leaves the computer. Shares and devices stay
excluded, links are never followed.

### The record (`marks.rs`)
`marks.json` gains `branches`: repository key to branch name to `{ scope, note }`, written only
when not empty. The map is checked entry by entry on reading (a broken entry is dropped, a
`branches` that is no object makes the file broken as any other field does), bounded to
`MAX_BRANCH_RECORDS` 1000 records (`too-large` past it), and follows the rules of the other
marks: a note's new ID carries its record over, a note gone removes it (`prune`).

### The service (`service.rs`)
- `project_branch(folder)`: the branch and its title, or nothing (no repository, detached,
  unreadable).
- `find_branch(folder)`: the branch and its note, if any. The record wins when its note is still
  listed, also in another project scope (another worktree's project, `folder_for_key`); otherwise
  the newest note of the folder's scope titled with the branch, which is then recorded (only while
  the notes are writable; a failed write is logged, the note is still found).
- `create_branch(folder, branch, color)`: refuses while read only; validates the branch again
  with `valid_branch` and makes sure the folder still lies in a readable repository, for its key
  (`NoRepository` otherwise, code `invalid`). It does not demand that the branch is still the one
  checked out: the draft was opened for that branch, and a switch while typing must not move the
  typed text to another branch's note. Finds first, else makes the note under the scope lock with `create_note` (5000 notes limit kept),
  with the new note color, records it and marks it new (`new_marked`), so an empty one goes on
  quit as the note of the day does.

### Commands
Three hub-only commands (`hub_only(&window)`, `allow-project-branch`, `allow-find-branch-note`,
`allow-create-branch-note` in `capabilities/hub.json` only): `project_branch(folder)`,
`find_branch_note(folder)` and `create_branch_note(folder, branch)`. The window names only a
folder for reading; the backend reads the branch itself. The folder is held to what the shared
notes' commands allow (`shared::project_folder`, built on `shared::folder_of`; security review
N1): a valid project path (`settings::valid_project`: absolute, at most 4096 characters, no control
character) that is "This project" (`Requests::project`) or a scope whose `folder.json` names it;
the path read is the one the app knows. Each command reads files, so it runs on a blocking thread
(`tauri::async_runtime::spawn_blocking`, as `shared::run`; security review N3). The branch `create_branch_note` takes is
checked by git's ref name rules and needs the folder to lie in a readable repository; it is the
branch the draft was opened for, which may differ from the one checked out by then.

### The notes area
- `useNotesArea` reads the project's branch when the project changes and whenever the window gets
  the focus (a branch is switched in a terminal or in Hangar); an answer for another project
  counts as none, the same answer as before changes no state. The reads go through `gatedRead`
  (`src/gatedRead.ts`): one at a time, at most one start a second, and a request meanwhile is
  served once allowed, so a burst of focus events costs one read and the last switch is still
  seen (security review N3).
- The branch button (`.list-branch`, `BranchIcon`) stands beside the calendar at the Project
  level while a branch is known; the File menu offers "Note for this branch" while a branch is
  known. Both call `openBranch`: the found note opens in its project (the sidebar switches to it
  if another worktree's project holds it; on the desktop it comes to the front there); without one
  a draft titled with the branch starts and becomes the branch's note once you type
  (`createBranchNote`); an existing note found then keeps its text and gets the typed text below
  it, as the note of the day does; a new branch note left empty is deleted. Without a branch a
  quiet line says so (`branch.none`); read only says so too (`branch.readOnly`).
- `{{branch}}` in a template becomes the branch of the note's project as the backend titled it
  (`branch_title`, invisible characters dropped), nothing in the private notes or without a branch.
  `branchPlaceholder` cleans it again as `{{project}}`: direction marks, embeddings, overrides,
  isolates, zero width space, word joiner, byte order mark and soft hyphen are dropped (the joiners
  U+200C and U+200D stay), so no U+202E turns the note's text around.
- At the list's least width (240 px) the third button left the search a few letters wide. Below a
  list top of 280 px with the branch's button, the empty search rests as its magnifier, a square
  like the buttons, the "+" at the row's end; it opens on a click or Tab (the field keeps its
  name), and once it holds a search it takes the calendar's and the branch's room. The row keeps
  its one height, so the head line still runs through. A container query on `.list-top`; checked
  in the harness at 240 px, resting and with a search.

### Search filter
A `branch:` filter is not built. The record names one note per branch, which the button opens
already; a filter would need the branch of every project at search time (a read of each
project's git files per keystroke) or a stored branch per note. Kept as an idea.

## Consequences
- One click from a project to its branch's note; switching branches leads elsewhere with the same
  click; worktrees share notes; the note is an ordinary note (search, links, desktop, versions).
- No process and no Git installation needed. A repository in the reftable format, a detached
  HEAD, a folder outside a repository and a link on the way show no button.
- `marks.json` carries up to 1000 branch records. Records of branches long merged stay until their
  note goes; they are a few dozen bytes each.
- The window asks for the branch on each focus, at most once a second: a few small file reads,
  capped, on a blocking thread.
- A `.git` at a drive's root is never taken for a folder below it; a project kept directly in such
  a repository's subfolders shows no button.

## Evidence
- Tests: `branch.rs` (plain repository, worktrees and submodules with real files under
  `tests/.tmp/`, detached and invalid heads, outside a repository and not local, `.git` files that
  lead astray, drive-relative `gitdir:`, resolved paths on a share, a crafted folder never taking
  another repository's key, a drive root's `.git`, links and junctions on the way never followed,
  branch rules, titles and stems, keys), `src-tauri/src/shared.rs`
  (`a_branch_is_read_only_in_a_project_the_app_knows`), `src/gatedRead.test.ts` (fake timers), `marks.rs` (records per repository and branch, carried over and pruned, bounded, checked
  one by one), `service.rs` (found and made once, none without a branch, worktrees share, the
  rules of new notes: limit, removal on quit, too large, read only), `src/templates.test.ts`
  (`{{branch}}`, invisible and direction characters), `src/NotesArea.test.tsx` (button only with a branch, draft and creation, a note
  of another worktree's project, the branch gone, read only, the File menu, a template, focus
  bursts read once),
  `src/securityConfig.test.ts` (the three permissions hub only).
- Harness: scene `branch` (check only) in `tools/readme-shots/run.mjs`.
