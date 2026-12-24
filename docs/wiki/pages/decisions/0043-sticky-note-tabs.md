---
title: "ADR 0043: Sticky notes as tabs of one window"
type: decision
status: accepted
superseded_by:
tags: [sticky-notes, tabs, windows, webview2, settings, security]
sources: []
created: 2026-12-24
updated: 2026-12-24
---

# ADR 0043: Sticky notes as tabs of one window

## Context
The owner asked for tabs in the note window, as in the Windows Notepad: further notes attached to
the window that is open, and "New note" as a tab instead of one more window, depending on a
setting. [[0001-foundation]] chose one window per note and rejected a single window with tabs as
the only way. This decision adds tabs as a choice; one window per note stays the default.

Constraint: a sticky window's label names its note (`note-<scope>-<id>`), and every command of a
sticky note takes the note from that label. A sticky view can therefore never read, change or
delete another note. Saving, conflicts, deletion and quitting are built on it too.

## Options
| Option | Advantage | Disadvantage |
| --- | --- | --- |
| One WebView with many notes | one WebView per group | the label no longer names the note: every command, permission and save request of the sticky notes has to change, and one view may touch several notes |
| A window with several child WebViews | the label rule could stay per WebView | needs Tauri's unstable multi-webview API; focus, rolling up and docking are built on `WebviewWindow` |
| A group of ordinary sticky windows at one place, only the active one visible (chosen) | label rule, editor, saving, undo and cursor stay as they are; without tabs nothing changes | one WebView per tab that was opened; a switch swaps two windows |

## Decision
- **Group:** an ordered list of private notes with exactly one active note. Only the active note's
  window is visible. A group of one is an ordinary sticky note and shows no tab strip.
- **Pure rules** in the core (`ui/tabs.rs`): add after the active tab, activate, close (the right
  neighbor becomes active, else the left one), detach, restore. States are types, with tests.
- **Switching:** the target window takes the place, size, "keep on top" and rolled-up state of the
  active one, is shown, and only then the former one is hidden. Hidden windows rest
  (`ui::presence`). The former view saves first; if it cannot, its tab stays active and says why.
- **Lazy windows:** at the start only the active note of a group gets a window; the others are
  built when first activated. All of them count as on the desktop, so the notes area does not
  edit them.
- **Storage:** one optional entry per note in `meta.json` (group, tab number, order, active), written
  only while the note is in a group. An older build drops it and the notes open as separate windows.
- **Setting** "Open sticky notes": "In their own window" (default) or "As tabs". It applies to new
  notes (tray, global keys, command line, plus button, Ctrl+N) and to notes put on the desktop
  from the notes area. With tabs the target is the sticky window used last, else a new window.
  In a window that already has tabs the plus button always adds a tab; it stands right after the
  last tab there, and in the header while the window holds one note.
- **Order:** dragging a tab along the strip moves it, as Ctrl+Shift+PageUp and PageDown do on a
  focused tab. The window names its tab and the new place; which tab is shown stays the same.
- **Color:** each tab has the tone of its own note with its edge tone on top; a dot in the note's
  color was too small to tell the color.
- **By hand, whatever the setting:** "Attach as tab" in the notes area's note menu, "Move to its
  own window" in the sticky note's menu.
- **Closing:** the cross on a tab puts that note back into the list; the cross of the window does
  so with all of its tabs. One that cannot save keeps the window and becomes active.
- **No answer:** a view that does not answer a save request within 2 s keeps its tab at the first
  attempt to close it, without becoming active: a view that hangs could not be closed from there. A
  second attempt within 10 s closes it anyway, as leaving an unsaved note does. The window says so after the first
  one. "Move to its own window" has no second attempt. A switch goes on
  without the answer, since the former view lives on and can still save.
- **Keys:** Ctrl+Tab and Ctrl+Shift+Tab switch, in `src/shortcuts.ts`. The strip follows the
  WAI-ARIA tabs pattern and scrolls when it is full.
- **Security:** a view learns only title and color of the tabs in its own group, with the
  tab number, which one is active, which is its own and "keep on top"; no ID, scope or path. Activating,
  closing and detaching name a tab; the backend refuses any note outside the caller's group,
  checked again together with the change after the wait for a save.
  Reading and writing text stay bound to the window's own label.
- **"Only with its project"** ([[0028-project-sticky]]) rests while a note is in a group and
  applies again once it stands alone. "Arrange" and "Show all" treat a group as one note. A note
  from the clipboard that peeks never joins a group by itself; attached by hand, it stops peeking.

## Non-goals
- Shared (team) notes as tabs: their windows have labels and a life of their own; later.
- Dragging tabs out of a window or into another one; later.

### Showing a window without a jump (2026-12-24)
- A view reports ready only once the note, the first answer about its tabs and the notes' font are
  there and drawn; a failed answer and a font slower than 300 ms do not hold it back.
- A visible window of a group always marks its own tab, so a list from before it was shown never
  moves the mark, swallows a click or misleads `Ctrl+Tab`.
- A change from outside replaces only what differs in the text: the cursor and the undo history stay.
- Sticky notes ask Windows for no show and hide animation.

> [!question] Unverified
> Whether a switched-to window still flashes an old or empty frame in a release build.

## Consequences
- The number of tabs has no upper limit yet.
- Memory grows with the number of tabs opened in a run, as with separate windows today.
- > [!question] Unverified
  > Whether the swap of two transparent windows is free of flicker on real Windows; a hand check.
- While its window closes, a note takes no text: the backend asks the other tabs one after another,
  and a word typed meanwhile would go with the window. A refused close unlocks it again.
- Closing another tab hands the focus on: by key to the neighboring tab, otherwise to the text.
- Test gap: the rules are tested in the core (`ui/tabs.rs`), the flows in `sticky_tabs.rs` that need
  real windows are not (taking a switch or an attach back when the window does not come, a tab that
  joins during "close all", an unsaved tab whose note is gone).
