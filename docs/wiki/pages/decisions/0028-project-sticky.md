---
title: "ADR 0028: Sticky notes shown only with their project"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, projects, hangar, git, windows, security]
sources: []
created: 2026-12-03
updated: 2026-12-03
---

# ADR 0028: Sticky notes shown only with their project

## Context
A person with several projects keeps a few sticky notes per project on the desktop. While they
work in one project in Hangar, the notes of the others are noise. Hangar already says which
session is active: its local channel's `sessions` route marks the entry with `active: true`
(`view.active == Some(session.id)`), and a switch of the active session is part of the sessions'
fingerprint, so it emits `sessions-changed` and wakes a long poll (Hangar's `hangar_channel.rs`
and `note_sends.rs`, read for this decision). Hangar Note's link to that channel exists
([[0020-send-to-hangar]]): one poll thread that runs only while something wants it
(`LinkSink::area_shown`, `team_wanted`) and reads the sessions at the start of every run.

Constraints: the option is the person's, per note, default off, so nothing changes without it;
fail-open: without a trustworthy answer every sticky note shows; Hangar's folder is another
process's word; windows are hidden, never closed, and keep place and size
([[0010-stay-on-tauri]]); reappearing never takes the focus; no constant load while no note uses
the option; Hangar Note's own data only by read, modify, write under its lock
([[0005-shared-notes-folder]]).

## Options

### What "the project is active" means
- **The active session's folder lies in the project's folder** (chosen, first rule): an agent or a
  shell started in `atlas/web` works in project `atlas`.
- **A worktree of the same repository counts** (chosen, second rule): both folders lie in
  checkouts whose git files name the same repository key, and the active folder sits at the
  project's place below its checkout or deeper. The key is the one [[0027-branch-note]] confirms
  (`branch::checkout`: a worktree only when git's back link names its `.git` file), so a crafted
  `.git` file cannot make an unrelated folder count. A project in a subfolder of a monorepo
  matches only the same subfolder of a worktree.
- **Hangar's session title or program** (rejected): says nothing reliable about the project.

### How the active session is learnt
- **The existing poll, also while a sticky note follows its project** (chosen): `LinkSink` gains
  `project_wanted` and `active_changed`; `Worker::wanted` ORs `project_wanted` in. Every read of
  the sessions tells the sink the active folder; after a `sessions-changed` the poll reads the
  sessions again when `project_wanted` (at most once per round, and every round lasts at least
  250 ms, `MIN_ROUND`). Two failed polls in a row (`GONE_AFTER`) tell `None`.
- **A second poll or timer** (rejected): duplicate load and a second failure model.

### What the window does
- **Hide and show the same window** (chosen): `window.hide()` plus the WebView's rest
  (`windows::sight`, ADR 0010), back with `show_quietly` (`SW_SHOWNOACTIVATE` on Windows).
- **Close and reopen** (rejected): loses the editor's state, costs a WebView start, and would
  change `open` in `meta.json`.

## Decision

**Option.** "Show only with the active project" in a private project sticky note's menu, below
"See-through when not in use", only for a note of a project (never the private scope; the backend
refuses `set_note_project_only` for it), and only while Hangar is installed or the option is on
already (so it can always be switched off). Stored as `projectOnly` in the note's `meta.json` entry
beside `open`, place and size, written only while on (`NoteLook::project_only`, read, modify,
write under `.meta.json.lock`). An older build drops the field on its next write of that entry;
the note then simply shows.

**Matching** (`crates/hangar-note-core/src/project_sticky.rs`). `place_of` accepts Hangar's folder
only when it passes a project folder's checks (`settings::valid_project`: absolute, at most the
length of one, no control character; `access::on_local_disk`, not `access::on_network_drive`)
and has no `..`; the link has checked it as a `--folder` before (`client::checked_folder`). Then
it reads only the git files of ADR 0027 on the way up (never `HEAD`), each folder at most once a
minute, at most 64 kept (`Places`). `belongs(project, active)` is pure: the folder rule in
`notes::normalize_path`'s form (one separator, `\\?\` stripped, case folded on Windows; a prefix
counts only at a separator, so `C:\pro` is not `C:\project`), else the repository rule. 8.3 short
names are not resolved: a project and a session must name the folder in one form.

**State** (`ProjectGate`). Per window label an entry with an explicit `Presence` (`Shown`,
`HidingDeferred`, `HiddenByProject`), and per sticky window its `Focus` (`Here`, `Leaving(token)`,
`Elsewhere`); the context is `Active::Unknown` or `Active::In(place)`. `Unknown` shows every note
(fail-open): before Hangar's first answer, with Hangar not installed, gone or failing, with no
active session, or with a refused folder. A new context applies after it held for `SETTLE` (300 ms):
`propose` hands out a token, `settle` applies it only if it is still the latest, and a return to the
applied context before that drops the waiting one, so a quick switch and back changes nothing. With
the last tracked note gone the gate forgets the context, and the poll stops if nothing else wants
it.

**Held by the person.** A note the person just put on the desktop, switched the option on for or
brought to the front (`windows::show_and_focus`: "Bring to front", the tray's "Show all notes",
opening it from the list) shows until the context changes after that; one held while the context was
unknown takes the first context that comes as its own. The context is the active session's folder,
not the project: a switch to a session in another folder ends the hold even within the same project,
while sessions that share one folder change nothing. "Arrange sticky notes" leaves hidden ones where
they are: it arranges what is in sight. At the app's start restored notes follow the context as soon
as it is known.

**Never under the person's fingers.** A note with the keyboard focus is not hidden when a context
hides it: it becomes `HidingDeferred` (on screen, not listed as hidden) and hides once the focus
left it for `SETTLE`. The gate learns the focus of every private sticky window from
`WindowEvent::Focused`, following its project or not, and forgets it when the window is gone
(`focused`, `blurred`, `closed`); a note that begins to follow its project therefore knows its focus
without asking the window, whose answer could be older than an event that came meanwhile (security
finding L3). A loss of a following note's focus hands out a token (`blurred`); after the wait,
`left` checks that token and moves the note in one step under the lock, so a context settled in
between is never lost (finding L4), and of many quick losses only the latest acts. One wait runs per
series of losses: only a loss while none was `Leaving` starts one, and the running wait reads the
newest token from the gate after each sleep (`loss`: `Due`, `Newer`, `Over`), so each loss still
gets its full `SETTLE` and a burst costs one thread. Before deciding, the wait asks the window once:
if it still has the focus (its view lost it to the window itself, as a drag by the header may do),
`still_here` keeps it, but only while that loss is the latest, so it never overrides a newer event
as a plain `focused` would; if not, or without an answer, `left` decides. A window that follows
nothing is elsewhere at once and starts no wait. The note's menu, dialogs and search are drawn
inside its WebView and the app opens no native popup or dialog for a sticky note (the browser's own
context menu is blocked), so an open menu keeps the focus and the note. If the context lets it stay
meanwhile, or the person holds it, it stays.

> [!question] Unverified
> Whether Tauri 2 on Windows reports a short `Focused(false)` and `Focused(true)` while the focus
> moves between the window and the WebView2 child window, or a `Focused(false)` without a return
> while a drag by the header runs; not measured. The wait and the window's own answer make both
> harmless.

**Windows** (`src-tauri/src/project_sticky.rs`). Steps `Hide` and `Show` carry the generation of
their entry, which changes with every presence change and every hold. The app takes a step only
while `ProjectGate::current` says it still stands, and checks again after the window call: the
gate's lock is never held across a window call (that call may wait for the main thread, which
may want the lock), so a `summon` or `untrack` slipping in between is set right from the gate's
state at once. A hidden window does not show by itself when its view reports ready or after the
4 s fallback (`show_ready`, `show_later`). The notes area gets `sticky-hidden-changed` and asks
`hidden_stickies`; its row mark becomes the struck through desktop, quieter than the others, and
reads "On the desktop, hidden right now", and the open note's panel says that another project is
active, with "Bring to front" and "Edit here".

**The first read.** When the first note begins to follow its project, the app reads the sessions
once (`HangarLink::active_folder_now`) so an already running poll need not wait for the next
change. That answer applies only while the gate knows nothing and nothing waits
(`ProjectGate::propose_if_unknown`), so it never overrides a newer word of the poll, and it is
not read at all without a poll thread (nothing would correct it later; the notes stay shown).

**Commands and permissions.** `set_note_project_only` (capability `note`, private sticky windows
only; the note comes from the window's label) and `hidden_stickies` (capability `hub` only, scope
keys and note IDs, no path). No new window, file or network permission; the only network use is
the existing local channel to Hangar.

**Shared sticky notes** (vault and team, [[0021-solo-vaults]], [[0022-team-vaults]]) are left out
for now: their labels are per run, they reopen only after the vault opens, their look is parsed
strictly in four places, and their windows interact with the team poll's `sticky_shown`. The gate is
keyed by window label, so they can join later without a change to it.

## Consequences
- With the option off everywhere nothing changes: no extra poll, no file read.
- With it on, Hangar's channel is long polled while the app runs; each switch of the active
  session costs one sessions read and, once a minute per folder, a few small git file reads.
- Hangar must run with its channel for the option to hide anything; otherwise notes show.
- On Windows reappearing does not take the focus (`SW_SHOWNOACTIVATE`, as for a peek,
  [[0017-quick-search-and-clipboard-note]]); macOS and Linux are not built yet.

> [!question] Unverified
> Elsewhere than on Windows a plain `show` may take the focus, and a note hidden while minimized
> may come back restored rather than minimized (`SW_SHOWNOACTIVATE` restores a minimized window
> by its documented behaviour; not measured here).

## Evidence
- Core tests: `project_sticky::tests` (folder rule with Windows spellings and the prefix trap,
  worktrees on disk under `tests/.tmp/` with a crafted `.git` file, gate transitions, settle and
  debounce, fail-open, held, forgetting, the place cache, the deferred hiding under the focus, only
  the latest loss of the focus acting, one wait per series of losses, a loss the window did not have
  (`still_here` with a current and a stale token), a context settled while the focus leaves, a note
  tracked after its focus left, steps overtaken by a newer change, the first read never overriding
  the poll), `meta::tests::project_only_is_kept_per_note_and_written_only_when_on`,
  `branch::tests::a_checkout_names_its_top_and_the_repository_s_key`.
- Link tests against a fake Hangar channel under `tests/.tmp/` (`to_hangar::tests`): no poll
  without the option, every switch reaches the sink, a refused folder and no active session read
  as unknown, at most one sessions read per round, the poll stops once no note follows, a Hangar
  that goes away reads as unknown.
- Frontend: the menu item only for a project's note and only with Hangar installed or the option
  on (`NoteWindow.test.tsx`), the notes area's mark and panel (`NotesArea.test.tsx`,
  `projectSticky.test.ts`), the parser (`api.test.ts`), the capabilities
  (`securityConfig.test.ts`).
- README harness check scenes `project-sticky` and `project-hidden`.
- Not checked by hand: the real switch in Hangar, the window hide and show on the desktop, the
  focus events of a real sticky window.
