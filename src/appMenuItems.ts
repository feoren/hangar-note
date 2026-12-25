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

import type { AppMenuGroup, AppMenuItem } from "./AppMenu";
import type { Translate } from "./i18n";
import { LOOK_NAMES, LOOKS, type Look } from "./looks";
import {
  editShortcutLabel,
  findShortcutLabel,
  hubShortcutLabel,
  levelShortcutLabel,
  printShortcutLabel,
  sidebarShortcutLabel,
} from "./shortcuts";
import { PLATFORM, type NotesModel } from "./useNotesArea";

export interface SidebarState {
  shown: boolean;
  toggle: () => void;
}

/** What Help's items do; the dialogs and the way into the settings live in NotesArea.tsx. */
export interface HelpActions {
  /** "Keyboard shortcuts". */
  showKeys: () => void;
  /** "Third-party licenses". */
  showLicenses: () => void;
  /** Whether this build updates itself (`UpdateView.enabled`): "Check for updates" only then. */
  updates: boolean;
  /** "Check for updates". */
  checkUpdates: () => void;
}

/** Help: the shortcuts, then "Check for updates" where the build has updates, then the licenses. */
export function helpItems(t: Translate, help: HelpActions): AppMenuItem[] {
  const separator = (key: string): AppMenuItem => ({ type: "separator", key });
  return [
    { type: "action", label: t("menu.keys"), run: help.showKeys },
    ...(help.updates
      ? [
          separator("sep-updates"),
          {
            type: "action",
            label: t("update.check"),
            run: help.checkUpdates,
          } satisfies AppMenuItem,
        ]
      : []),
    separator("sep-licenses"),
    { type: "action", label: t("menu.licenses"), run: help.showLicenses },
  ];
}

export function appMenuGroups(
  m: NotesModel,
  side: SidebarState,
  look: Look,
  help: HelpActions,
  openDeskSets: () => void,
): AppMenuGroup[] {
  const { t } = m;
  const separator = (key: string): AppMenuItem => ({ type: "separator", key });
  const exportOpen = m.exportOpen;
  const printOpen = m.printOpen;

  const file: AppMenuItem[] = [
    {
      type: "action",
      label: t("notes.new"),
      // The notes area's quick note; Ctrl+N alone is a note window's key.
      shortcut: hubShortcutLabel("quickNote", PLATFORM, t),
      disabled: !m.canCreate,
      run: m.newNote,
    },
    { type: "action", label: t("tray.today"), run: m.openToday },
    // Only while the project has a branch checked out (ADR 0027): nothing to grey out otherwise.
    ...(m.branchLabel === null
      ? []
      : [{ type: "action", label: t("branch.open"), run: m.openBranch } satisfies AppMenuItem]),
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
    { type: "action", label: t("import.menu"), disabled: !m.canCreate, run: m.openImport },
    // Windows Sticky Notes exists on Windows only (ADR 0031).
    ...(PLATFORM === "windows"
      ? [
          {
            type: "action",
            label: t("import.stickyMenu"),
            disabled: !m.canCreate,
            run: m.openImportSticky,
          } satisfies AppMenuItem,
        ]
      : []),
    { type: "action", label: t("notes.openFolder"), run: m.revealFolder },
    separator("sep-settings"),
    {
      type: "action",
      label: t("notes.settings"),
      run: () => {
        m.openPlace("settings");
      },
    },
  ];

  const edit: AppMenuItem[] = [
    ...(["undo", "redo"] as const).map((command): AppMenuItem => ({
      type: "action",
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
      label: t("menu.find"),
      disabled: m.emptyMode || m.view !== "browse" || m.level === "team",
      run: m.focusSearch,
    },
    ...(["find", "replace"] as const).map((action): AppMenuItem => ({
      type: "action",
      label: t(action === "find" ? "find.menu" : "find.replaceMenu"),
      shortcut: findShortcutLabel(action, PLATFORM, t),
      disabled: !(action === "find" ? m.canFind : m.canReplace),
      run: () => {
        m.findOpen(action);
      },
    })),
  ];

  const view: AppMenuItem[] = [
    {
      type: "action",
      label: t("nav.toggle"),
      shortcut: sidebarShortcutLabel(PLATFORM, t),
      checked: side.shown,
      run: side.toggle,
    },
    separator("sep-levels"),
    ...m.levelTabs.map((tab, index): AppMenuItem => ({
      type: "action",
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
      label: t(LOOK_NAMES[each]),
      checked: each === look,
      radio: true,
      run: () => {
        m.chooseLook(each);
      },
    })),
    separator("sep-top"),
    { type: "action", label: t("note.keepOnTop"), checked: m.onTop, run: m.toggleOnTop },
    separator("sep-stickies"),
    // Every sticky note on the desktop, not this window (ADR 0018).
    { type: "action", label: t("tray.arrange"), run: m.arrangeStickyNotes },
    { type: "action", label: t("sets.menu"), run: openDeskSets },
  ];

  return [
    { label: t("menu.file"), items: file },
    { label: t("menu.edit"), items: edit },
    { label: t("menu.view"), items: view },
    { label: t("menu.help"), items: helpItems(t, help) },
  ];
}
