// What the app menu holds (AppMenu.tsx), built from the notes area's state: File, Edit, View, Help.
// Only what works in this window: no item for something the window cannot do (no "Quit": the tray
// quits the app; no cut, copy and paste: the editor's own keys do that, and a menu cannot read the
// clipboard; no "About": the sidebar's header shows the version). Help also opens the third-party
// licenses (ADR 0026). Items that need an open note are greyed out while none is open; the note of
// the project's branch (ADR 0027) is offered only while the project has a branch checked out.
// "Print …" (ADR 0037) prints the open note, on paper or as a PDF through the print dialog.
// "Import notes" (ADR 0029) brings a folder of Markdown files into where "New note" writes.
// Help's "Check for updates" (ADR 0014) is there only in a build that updates itself (no debug
// build, no platform without updates); it opens the settings at their section on updates and
// starts a check there, never a second place or dialog for it.
//
// An entry's `id` is its name in the command search (ADR 0059), which offers the same entries.
// "Export …" and "Print …" have none: the open note's own menu brings them there.

import { createElement } from "react";

import type { AppMenuGroup, AppMenuItem } from "./AppMenu";
import type { Translate } from "./i18n";
import { LayoutPicture } from "./LayoutGlyph";
import { LOOK_NAMES, LOOKS, type Look } from "./looks";
import {
  editShortcutLabel,
  findShortcutLabel,
  focusShortcutLabel,
  paneShortcutLabel,
  hubShortcutLabel,
  levelShortcutLabel,
  paletteShortcutLabels,
  printShortcutLabel,
  sidebarShortcutLabel,
} from "./shortcuts";
import { LAYOUT_IDS, LAYOUT_NAMES } from "./snapLayouts";
import { PLATFORM, type NotesModel } from "./useNotesArea";

export interface SidebarState {
  shown: boolean;
  toggle: () => void;
}

/** The focus mode (ADR 0063): offered while a note is in sight. */
export interface FocusState {
  on: boolean;
  offered: boolean;
  toggle: () => void;
}

/** What Help's items do; the dialogs and the way into the settings live in NotesArea.tsx. */
export interface HelpActions {
  /** "Keyboard shortcuts". */
  showKeys: () => void;
  /** "First steps": the introduction again (ADR 0064). */
  showIntro: () => void;
  /** "Third-party licenses". */
  showLicenses: () => void;
  /** Whether this build updates itself (`UpdateView.enabled`): "Check for updates" only then. */
  updates: boolean;
  /** "Check for updates". */
  checkUpdates: () => void;
}

/** Help: the first steps, the shortcuts, then "Check for updates" where the build has updates, then the licenses. */
export function helpItems(t: Translate, help: HelpActions): AppMenuItem[] {
  const separator = (key: string): AppMenuItem => ({ type: "separator", key });
  return [
    { type: "action", id: "intro", label: t("intro.title"), run: help.showIntro },
    { type: "action", id: "keys", label: t("menu.keys"), run: help.showKeys },
    ...(help.updates
      ? [
          separator("sep-updates"),
          {
            type: "action",
            id: "update",
            label: t("update.check"),
            run: help.checkUpdates,
          } satisfies AppMenuItem,
        ]
      : []),
    separator("sep-licenses"),
    { type: "action", id: "licenses", label: t("menu.licenses"), run: help.showLicenses },
  ];
}

export function appMenuGroups(
  m: NotesModel,
  side: SidebarState,
  look: Look,
  help: HelpActions,
  openDeskSets: () => void,
  openPalette: () => void,
  focus: FocusState,
): AppMenuGroup[] {
  const { t } = m;
  const separator = (key: string): AppMenuItem => ({ type: "separator", key });
  const exportOpen = m.exportOpen;
  const printOpen = m.printOpen;

  const file: AppMenuItem[] = [
    {
      type: "action",
      id: "new",
      label: t("notes.new"),
      // The notes area's quick note; Ctrl+N alone is a note window's key.
      shortcut: hubShortcutLabel("quickNote", PLATFORM, t),
      disabled: !m.canCreate,
      run: m.newNote,
    },
    { type: "action", id: "today", label: t("tray.today"), run: m.openToday },
    // Reading the screen exists on Windows only (ADR 0066).
    ...(PLATFORM === "windows"
      ? [
          {
            type: "action",
            id: "screenClip",
            label: t("screenClip.menu"),
            disabled: !m.canCreate,
            run: m.takeScreenClip,
          } satisfies AppMenuItem,
        ]
      : []),
    // Only while the project has a branch checked out (ADR 0027): nothing to grey out otherwise.
    ...(m.branchLabel === null
      ? []
      : [
          {
            type: "action",
            id: "branch",
            label: t("branch.open"),
            run: m.openBranch,
          } satisfies AppMenuItem,
        ]),
    {
      type: "action",
      label: t("notes.export"),
      disabled: exportOpen === null,
      run: () => {
        exportOpen?.();
      },
    },
    // The open note on paper or as a PDF (ADR 0037); greyed out while none is open.
    {
      type: "action",
      label: t("notes.print"),
      shortcut: printShortcutLabel(PLATFORM, t),
      disabled: printOpen === null,
      run: () => {
        printOpen?.();
      },
    },
    // Into where "New note" writes (ADR 0029): greyed out where nothing can be written.
    {
      type: "action",
      id: "import",
      label: t("import.menu"),
      disabled: !m.canCreate,
      run: m.openImport,
    },
    // Windows Sticky Notes exists on Windows only (ADR 0031).
    ...(PLATFORM === "windows"
      ? [
          {
            type: "action",
            id: "importSticky",
            label: t("import.stickyMenu"),
            disabled: !m.canCreate,
            run: m.openImportSticky,
          } satisfies AppMenuItem,
        ]
      : []),
    { type: "action", id: "folder", label: t("notes.openFolder"), run: m.revealFolder },
    // Empty, equal and long unused notes (ADR 0073).
    {
      type: "action",
      id: "cleanup",
      label: t("cleanup.menu"),
      run: () => {
        m.openPlace("cleanup");
      },
    },
    separator("sep-settings"),
    {
      type: "action",
      id: "settings",
      label: t("notes.settings"),
      run: () => {
        m.openPlace("settings");
      },
    },
  ];

  const edit: AppMenuItem[] = [
    ...(["undo", "redo"] as const).map((command): AppMenuItem => ({
      type: "action",
      id: command,
      label: t(command === "undo" ? "menu.undo" : "menu.redo"),
      shortcut: editShortcutLabel(command, PLATFORM, t),
      disabled: !m.canEdit,
      run: () => {
        m.editNote(command);
      },
    })),
    separator("sep-select"),
    {
      type: "action",
      id: "selectAll",
      label: t("menu.selectAll"),
      shortcut: editShortcutLabel("selectAll", PLATFORM, t),
      disabled: !m.canEdit,
      run: () => {
        m.editNote("selectAll");
      },
    },
    separator("sep-find"),
    {
      type: "action",
      id: "searchNotes",
      label: t("menu.find"),
      disabled: m.emptyMode || m.view !== "browse" || m.level === "team",
      run: m.focusSearch,
    },
    ...(["find", "replace"] as const).map((action): AppMenuItem => ({
      type: "action",
      id: action,
      label: t(action === "find" ? "find.menu" : "find.replaceMenu"),
      shortcut: findShortcutLabel(action, PLATFORM, t),
      disabled: !(action === "find" ? m.canFind : m.canReplace),
      run: () => {
        m.findOpen(action);
      },
    })),
  ];

  const view: AppMenuItem[] = [
    // The command search (ADR 0059); without an ID, it does not find itself.
    {
      type: "action",
      label: t("palette.open"),
      shortcut: paletteShortcutLabels(PLATFORM, t).short,
      run: openPalette,
    },
    {
      type: "action",
      id: "ask",
      label: t("ask.title"),
      run: () => {
        m.openPlace("ask");
      },
    },
    separator("sep-palette"),
    {
      type: "action",
      id: "sidebar",
      label: t("nav.toggle"),
      shortcut: sidebarShortcutLabel(PLATFORM, t),
      checked: side.shown,
      run: side.toggle,
    },
    {
      type: "action",
      id: "focus",
      label: t("focus.mode"),
      shortcut: focusShortcutLabel(PLATFORM, t),
      checked: focus.on,
      disabled: !focus.offered,
      run: focus.toggle,
    },
    {
      type: "action",
      id: "board",
      label: t("board.title"),
      checked: m.taskBoard !== null,
      disabled: m.openText?.id == null || m.place !== null,
      run: m.toggleBoard,
    },
    ...layoutItems(m),
    separator("sep-levels"),
    ...m.levelTabs.map((tab, index): AppMenuItem => ({
      type: "action",
      id: `level:${tab.level}`,
      label: tab.level === "project" ? t("level.project") : tab.label,
      shortcut: levelShortcutLabel(index + 1, PLATFORM, t),
      checked: m.place === null && m.level === tab.level,
      radio: true,
      run: () => {
        m.chooseLevel(tab.level);
      },
    })),
    separator("sep-looks"),
    ...LOOKS.map((each): AppMenuItem => ({
      type: "action",
      id: `look:${each}`,
      label: t(LOOK_NAMES[each]),
      checked: each === look,
      radio: true,
      run: () => {
        m.chooseLook(each);
      },
    })),
    separator("sep-top"),
    {
      type: "action",
      id: "onTop",
      label: t("note.keepOnTop"),
      checked: m.onTop,
      run: m.toggleOnTop,
    },
    separator("sep-stickies"),
    // Every sticky note on the desktop, not this window (ADR 0018).
    { type: "action", id: "arrange", label: t("tray.arrange"), run: m.arrangeStickyNotes },
    { type: "action", id: "deskSets", label: t("sets.menu"), run: openDeskSets },
  ];

  return [
    { label: t("menu.file"), items: file },
    { label: t("menu.edit"), items: edit },
    { label: t("menu.view"), items: view },
    { label: t("menu.help"), items: helpItems(t, help) },
  ];
}

/** The notes side by side (ADR 0071), where the look and the window can show them. */
function layoutItems({ t, side, view }: NotesModel): AppMenuItem[] {
  if (!side.offered || view !== "browse") return [];
  const { layout, large } = side.arrangement;
  return [
    { type: "separator", key: "sep-layouts" },
    ...LAYOUT_IDS.map((each): AppMenuItem => ({
      type: "action",
      id: `layout:${each}`,
      label: t(LAYOUT_NAMES[each]),
      checked: each === layout,
      radio: true,
      icon: createElement(LayoutPicture, { layout: each }),
      run: () => {
        side.chooseLayout(each);
      },
    })),
    ...(side.several
      ? [
          {
            type: "action" as const,
            id: "paneNext",
            label: t("panes.next"),
            shortcut: paneShortcutLabel("next", PLATFORM, t),
            run: () => {
              side.stepFocus(1);
            },
          },
          {
            type: "action" as const,
            id: "paneLarge",
            label: t("panes.large"),
            shortcut: paneShortcutLabel("large", PLATFORM, t),
            checked: large || side.alone,
            disabled: side.alone,
            run: () => {
              side.toggleLarge();
            },
          },
        ]
      : []),
  ];
}
