// The commands of the command search (ADR 0059): not a list of their own, but what the menus
// already hold. The app menu's entries (appMenuItems.ts, those with an `id`), the open note's own
// menu, its colors and its tools, the places of the sidebar and the templates come together here,
// each with the handler its button has. So a new menu entry is found as soon as it has an ID, and
// a command that cannot run now is not in the list, because its menu does not offer it either.
//
// Nothing here deletes for good. "Delete note" goes into the trash with "Undo", as everywhere.

import type { ReactNode } from "react";

import type { AppMenuGroup } from "./AppMenu";
import { INSERTABLE_CALLOUTS } from "./callouts";
import { CalloutSymbol } from "./CalloutSymbol";
import { colorName, defaultColorName, isCustomColor, paletteColors } from "./colors";
import type { CommandText } from "./commandSearch";
import { DENSITIES, DENSITY_NAMES } from "./density";
import type { Format, TextCommand } from "./editorFormat";
import type { MessageKey } from "./i18n";
import {
  ArchiveIcon,
  ClipIcon,
  BoldIcon,
  BookmarkIcon,
  BranchIcon,
  BulletIcon,
  CalendarIcon,
  CopyIcon,
  DesktopIcon,
  ExpandIcon,
  ExportIcon,
  EyeIcon,
  FolderIcon,
  GearIcon,
  HangarLookIcon,
  HeadingIcon,
  HistoryIcon,
  InboxIcon,
  ImportIcon,
  InfoIcon,
  ItalicIcon,
  KeyboardIcon,
  LineNumbersIcon,
  LaterIcon,
  LinkIcon,
  ListDensityIcon,
  LockIcon,
  MergeIcon,
  MoonIcon,
  NoteIcon,
  NotesIcon,
  OutlineIcon,
  PaperLookIcon,
  PencilIcon,
  PersonIcon,
  PinIcon,
  PlusIcon,
  PrintIcon,
  RedoIcon,
  SearchIcon,
  SelectAllIcon,
  SendIcon,
  SidebarIcon,
  SparkleIcon,
  SplitIcon,
  StrikeIcon,
  SunIcon,
  TableIcon,
  TaskIcon,
  TodayIcon,
  TasksIcon,
  TeamIcon,
  TemplateIcon,
  TidyIcon,
  TrashIcon,
  UndoIcon,
  UpdateIcon,
} from "./icons";
import { LayoutPicture } from "./LayoutGlyph";
import type { MenuItem } from "./PopupMenu";
import { askSection } from "./settingsSections";
import { SymbolIcon } from "./symbolIcons";
import { SYMBOLS, symbolName } from "./symbols";
import { chatShortcutLabel, foldShortcutLabel, shortcutLabel } from "./shortcuts";
import { dotStyle, PLATFORM, type NotesModel } from "./useNotesArea";

export interface PaletteCommand extends CommandText {
  icon: ReactNode;
  shortcut?: string | undefined;
  /** A state with a check mark; `undefined` for a command without one. */
  checked?: boolean | undefined;
  danger?: boolean | undefined;
  run: () => void;
}

interface Dress {
  icon?: ReactNode;
  /** The words a command is looked for with beside its name, separated by commas. */
  words?: MessageKey;
}

const SIZE = 16;

/** Icon and further words by ID, or by the part of it before the colon ("look:paper"). */
const DRESS: Readonly<Partial<Record<string, Dress>>> = {
  screenClip: { words: "palette.words.screenClip" },
  // The open note
  split: { icon: <SplitIcon size={SIZE} />, words: "palette.words.split" },
  merge: { icon: <MergeIcon size={SIZE} />, words: "palette.words.merge" },
  attachFile: { icon: <ClipIcon size={SIZE} />, words: "palette.words.file" },
  desktop: { icon: <DesktopIcon size={SIZE} />, words: "palette.words.desktop" },
  attach: { icon: <DesktopIcon size={SIZE} />, words: "palette.words.attach" },
  pin: { icon: <PinIcon size={SIZE} />, words: "palette.words.pin" },
  inbox: { icon: <InboxIcon size={SIZE} />, words: "palette.words.inbox" },
  snooze: { icon: <LaterIcon size={SIZE} />, words: "palette.words.later" },
  cleanup: { icon: <TidyIcon size={SIZE} />, words: "palette.words.cleanup" },
  "place:later": { icon: <LaterIcon size={SIZE} />, words: "palette.words.later" },
  snippets: { icon: <PencilIcon size={SIZE} />, words: "palette.words.snippets" },
  archive: { icon: <ArchiveIcon size={SIZE} />, words: "palette.words.archive" },
  unarchive: { icon: <ArchiveIcon size={SIZE} />, words: "palette.words.archive" },
  rename: { icon: <PencilIcon size={SIZE} />, words: "palette.words.rename" },
  untickAll: { icon: <TaskIcon size={SIZE} />, words: "palette.words.task" },
  versions: { icon: <HistoryIcon size={SIZE} />, words: "palette.words.versions" },
  lock: { icon: <LockIcon size={SIZE} />, words: "palette.words.lock" },
  hangar: { icon: <SendIcon size={SIZE} /> },
  saveTemplate: { icon: <TemplateIcon size={SIZE} /> },
  moveToShared: { icon: <TeamIcon size={SIZE} /> },
  copy: { icon: <CopyIcon size={SIZE} />, words: "palette.words.copy" },
  export: { icon: <ExportIcon size={SIZE} />, words: "palette.words.export" },
  print: { icon: <PrintIcon size={SIZE} />, words: "palette.words.print" },
  reveal: { icon: <FolderIcon size={SIZE} />, words: "palette.words.folder" },
  delete: { icon: <TrashIcon size={SIZE} />, words: "palette.words.delete" },
  preview: { icon: <EyeIcon size={SIZE} />, words: "palette.words.preview" },
  lineNumbers: { icon: <LineNumbersIcon size={SIZE} /> },
  chat: { icon: <SparkleIcon size={SIZE} />, words: "palette.words.chat" },
  undo: { icon: <UndoIcon size={SIZE} /> },
  redo: { icon: <RedoIcon size={SIZE} /> },
  selectAll: { icon: <SelectAllIcon size={SIZE} /> },
  find: { icon: <SearchIcon size={SIZE} />, words: "palette.words.find" },
  replace: { icon: <SearchIcon size={SIZE} />, words: "palette.words.find" },
  // General
  intro: { icon: <SparkleIcon size={SIZE} />, words: "palette.words.intro" },
  new: { icon: <PlusIcon size={SIZE} />, words: "palette.words.new" },
  builtIn: { icon: <TemplateIcon size={SIZE} />, words: "palette.words.new" },
  own: { icon: <TemplateIcon size={SIZE} />, words: "palette.words.new" },
  manage: { icon: <TemplateIcon size={SIZE} /> },
  today: { icon: <CalendarIcon size={SIZE} />, words: "palette.words.daily" },
  branch: { icon: <BranchIcon size={SIZE} /> },
  import: { icon: <ImportIcon size={SIZE} />, words: "palette.words.import" },
  importSticky: { icon: <ImportIcon size={SIZE} />, words: "palette.words.import" },
  folder: { icon: <FolderIcon size={SIZE} />, words: "palette.words.folder" },
  settings: { icon: <GearIcon size={SIZE} />, words: "palette.words.settings" },
  searchNotes: { icon: <SearchIcon size={SIZE} />, words: "palette.words.find" },
  sidebar: { icon: <SidebarIcon size={SIZE} /> },
  focus: { icon: <ExpandIcon size={SIZE} />, words: "palette.words.focus" },
  layout: { words: "palette.words.layout" },
  paneNext: { icon: <LayoutPicture layout="pair" zone={1} />, words: "palette.words.layout" },
  paneLarge: { icon: <ExpandIcon size={SIZE} />, words: "palette.words.layout" },
  fold: { icon: <OutlineIcon size={SIZE} />, words: "palette.words.fold" },
  heading: { icon: <HeadingIcon size={SIZE} />, words: "palette.words.outline" },
  "level:private": { icon: <PersonIcon size={SIZE} /> },
  "level:project": { icon: <FolderIcon size={SIZE} /> },
  "level:team": { icon: <TeamIcon size={SIZE} /> },
  "look:hangar": { icon: <HangarLookIcon size={SIZE} />, words: "palette.words.look" },
  "look:paper": { icon: <PaperLookIcon size={SIZE} />, words: "palette.words.look" },
  onTop: { icon: <PinIcon size={SIZE} /> },
  arrange: { icon: <TidyIcon size={SIZE} />, words: "palette.words.stickies" },
  deskSets: { icon: <DesktopIcon size={SIZE} />, words: "palette.words.stickies" },
  keys: { icon: <KeyboardIcon size={SIZE} />, words: "palette.words.keys" },
  update: { icon: <UpdateIcon size={SIZE} />, words: "palette.words.update" },
  licenses: { icon: <InfoIcon size={SIZE} /> },
  theme: { words: "palette.words.theme" },
  symbol: { words: "palette.words.symbol" },
  density: { icon: <ListDensityIcon size={SIZE} />, words: "palette.words.density" },
  "place:day": { icon: <TodayIcon size={SIZE} />, words: "palette.words.today" },
  "place:calendar": { icon: <CalendarIcon size={SIZE} />, words: "palette.words.calendar" },
  "place:tasks": { icon: <TasksIcon size={SIZE} />, words: "palette.words.task" },
  "place:ask": { icon: <SparkleIcon size={SIZE} />, words: "palette.words.ask" },
  "place:archive": { icon: <ArchiveIcon size={SIZE} />, words: "palette.words.archive" },
  "place:trash": { icon: <TrashIcon size={SIZE} />, words: "palette.words.trash" },
  "place:locked": { icon: <LockIcon size={SIZE} />, words: "palette.words.lock" },
  search: { icon: <BookmarkIcon size={SIZE} /> },
  "scope:all": { icon: <NotesIcon size={SIZE} /> },
  scope: { icon: <FolderIcon size={SIZE} /> },
};

/** The text's formats with their icons; "link" shows no key, Ctrl+K needs selected text for it, and
 * a table has none. */
const FORMATS: readonly { format: TextCommand; name: MessageKey; icon: ReactNode }[] = [
  { format: "bold", name: "format.bold", icon: <BoldIcon size={SIZE} /> },
  { format: "italic", name: "format.italic", icon: <ItalicIcon size={SIZE} /> },
  { format: "strike", name: "format.strike", icon: <StrikeIcon size={SIZE} /> },
  { format: "heading", name: "format.heading", icon: <HeadingIcon size={SIZE} /> },
  { format: "bullet", name: "format.bullet", icon: <BulletIcon size={SIZE} /> },
  { format: "task", name: "format.task", icon: <TaskIcon size={SIZE} /> },
  { format: "table", name: "table.insert", icon: <TableIcon size={SIZE} /> },
  ...INSERTABLE_CALLOUTS.map((kind) => ({
    format: kind,
    name: `callout.insert.${kind}` as const,
    icon: <CalloutSymbol kind={kind} size={SIZE} />,
  })),
  { format: "link", name: "format.link", icon: <LinkIcon size={SIZE} /> },
];

/** The formats with a key of their own (shortcuts.ts). */
function hasKey(format: TextCommand): format is Exclude<Format, "link" | "table"> {
  return ["bold", "italic", "strike", "heading", "bullet", "task"].includes(format);
}

/** The Edit menu's entries that act on the open note; its search of the notes list does not. */
const NOTE_EDITS: ReadonlySet<string> = new Set(["undo", "redo", "selectAll", "find", "replace"]);

export function paletteCommands({
  m,
  groups,
  noteShown,
}: {
  m: NotesModel;
  groups: readonly AppMenuGroup[];
  /**
   * Whether the open note is what the person acts on: on the screen (a narrow window shows it or
   * the list), and no group of other notes selected.
   */
  noteShown: boolean;
}): PaletteCommand[] {
  const { t, note } = m;
  const make = (
    command: Omit<PaletteCommand, "icon" | "keywords"> & {
      icon?: ReactNode;
      keywords?: readonly string[];
    },
  ): PaletteCommand => {
    const dress = DRESS[command.id] ?? DRESS[command.id.split(":")[0] ?? ""];
    return {
      ...command,
      icon: command.icon ?? dress?.icon ?? <NoteIcon size={SIZE} />,
      keywords: [
        ...(command.keywords ?? []),
        ...(dress?.words === undefined ? [] : t(dress.words).split(",")),
      ],
    };
  };

  const menuCommands = groups
    .flatMap((group) => group.items)
    .flatMap((item): PaletteCommand[] => {
      if (item.type !== "action" || item.id === undefined || item.disabled === true) return [];
      const { id, label, shortcut, checked, icon, run } = item;
      // In a menu "Private" or "Paper" stands among its like; alone in a list it says too little.
      const name = id.startsWith("level:")
        ? t("palette.goTo", { name: label })
        : id.startsWith("look:")
          ? t("palette.look", { name: label })
          : label;
      const forNote = NOTE_EDITS.has(id);
      if (forNote && m.view === "browse" && !noteShown) return [];
      // On the page of a shared or locked note its search is all there is: no group of its own.
      const group = forNote && noteShown ? ("note" as const) : ("general" as const);
      return [make({ id, group, label: name, icon, shortcut, checked, run })];
    });

  const fromItem = (item: MenuItem, name?: MessageKey): PaletteCommand[] => {
    if (item.type !== "action" || item.disabled === true) return [];
    const { key, label, shortcut, checked, danger, run } = item;
    return [
      make({
        id: key,
        group: name === "palette.template" || key === "manage" ? "general" : "note",
        label: name === undefined ? label : t(name, { name: label }),
        // A category's color; else the icon below, in this list's size.
        icon: item.leading,
        shortcut,
        checked,
        danger,
        run,
      }),
    ];
  };

  return [
    ...(noteShown ? openNoteCommands() : []),
    ...sectionCommands(),
    ...menuCommands,
    ...(m.writable && m.selection.count >= 2
      ? [
          make({
            id: "merge",
            group: "general",
            label: t("restructure.mergeItem"),
            run: m.selection.merge,
          }),
        ]
      : []),
    ...(m.canCreate
      ? m
          .newFromItems()
          .flatMap((item) => fromItem(item, item.key === "manage" ? undefined : "palette.template"))
      : []),
    ...places(),
    make({
      id: "snippets",
      group: "general",
      label: t("snippets.manage"),
      run: () => {
        askSection("notes");
        m.openPlace("settings");
      },
    }),
    ...m.savedSearches.list.map((search) =>
      make({
        id: `search:${search.id}`,
        group: "general",
        label: t("savedSearch.open", { name: search.name }),
        run: () => {
          m.openSavedSearch(search);
        },
      }),
    ),
    ...DENSITIES.map((density) =>
      make({
        id: `density:${density}`,
        group: "general",
        label: t("palette.density", { name: t(DENSITY_NAMES[density]) }),
        checked: m.density === density,
        run: () => {
          m.chooseDensity(density);
        },
      }),
    ),
    make({
      id: "listPictures",
      group: "general",
      label: t("settings.listPictures"),
      checked: m.listPictures,
      run: m.toggleListPictures,
    }),
    make({
      id: "theme",
      group: "general",
      label: t(m.theme === "dark" ? "palette.light" : "nav.darkTheme"),
      icon: m.theme === "dark" ? <SunIcon size={SIZE} /> : <MoonIcon size={SIZE} />,
      run: m.toggleTheme,
    }),
  ];

  function openNoteCommands(): PaletteCommand[] {
    if (note?.id == null) return [];
    const editable = m.canEdit && !m.preview;
    // The search in the note comes with the Edit menu, where it also finds in other pages.
    const own = m.noteCommands().filter((item) => item.key !== "find");
    const isCategory = (item: MenuItem) => item.key.startsWith("category:");
    return [
      ...(note.onDesktop
        ? [
            make({
              id: "desktop",
              group: "note",
              label: t("notes.bringToFront"),
              run: m.bringToFront,
            }),
            make({
              id: "fromDesktop",
              group: "note",
              label: t("notes.backFromDesktop"),
              icon: <PencilIcon size={SIZE} />,
              run: () => void m.backFromDesktop(),
            }),
          ]
        : [
            make({
              id: "desktop",
              group: "note",
              label: t("notes.toDesktop"),
              run: () => void m.putOnDesktop(),
            }),
            make({
              id: "preview",
              group: "note",
              label: t("notes.preview"),
              checked: m.previewShown,
              run: m.togglePreview,
            }),
          ]),
      ...own.filter((item) => !isCategory(item)).flatMap((item) => fromItem(item)),
      ...(note.onDesktop || !m.chat.offered
        ? []
        : [
            make({
              id: "chat",
              group: "note",
              label: t("chat.title"),
              shortcut: chatShortcutLabel(PLATFORM, t),
              checked: m.chat.open,
              run: m.chat.toggle,
            }),
          ]),
      ...(note.onDesktop || m.preview
        ? []
        : [
            make({
              id: "lineNumbers",
              group: "note",
              label: t("footer.lineNumbers"),
              checked: m.lineNumbers,
              run: m.toggleLineNumbers,
            }),
          ]),
      ...(editable
        ? FORMATS.map(({ format, name, icon }) =>
            make({
              id: `format:${format}`,
              group: "note",
              label: t(name),
              icon,
              keywords: t("palette.words.format").split(","),
              shortcut: hasKey(format) ? shortcutLabel(format, PLATFORM, t) : undefined,
              run: () => {
                m.formatOpen(format);
              },
            }),
          )
        : []),
      ...own.filter(isCategory).flatMap((item) => fromItem(item, "palette.category")),
      // Only for a typed text: two dozen rows would bury the note's other commands.
      ...(m.writable
        ? [...SYMBOLS, ...(note.symbol === undefined ? [] : [null])].map((symbol) =>
            make({
              id: `symbol:${symbol ?? "none"}`,
              group: "note",
              label: t("palette.symbol", {
                name: t(symbol === null ? "symbol.none" : symbolName(symbol)),
              }),
              icon: symbol === null ? undefined : <SymbolIcon symbol={symbol} />,
              checked: symbol !== null && note.symbol === symbol,
              typedOnly: true,
              run: () => {
                m.pickOpenSymbol(symbol);
              },
            }),
          )
        : []),
      ...(m.writable
        ? paletteColors(m.ownColors, [note.color]).map((color) => {
            // A renamed color is still found by its own name and by what it looks like.
            const looks = isCustomColor(color) ? [] : t(`palette.words.${color}`).split(",");
            return make({
              id: `color:${color}`,
              group: "note",
              label: t("palette.color", { name: colorName(color, m.colorNames, t) }),
              keywords: [defaultColorName(color, t), ...looks],
              icon: <span className="swatch-dot" style={dotStyle(color)} />,
              checked: note.color === color,
              run: () => {
                m.pickOpenColor(color);
              },
            });
          })
        : []),
    ];
  }

  /** Folding and the headings of the note in sight, on a page of its own too (ADR 0063). */
  function sectionCommands(): PaletteCommand[] {
    const { sections } = m;
    if (sections === null || (m.view === "browse" && !noteShown)) return [];
    const { entries } = sections.store.get();
    if (entries.length === 0) return [];
    const group = noteShown ? ("note" as const) : ("general" as const);
    const { fold } = sections;
    return [
      ...(fold === null
        ? []
        : (
            [
              ["toggle", "section.toggle"],
              ["foldAll", "section.foldAll"],
              ["openAll", "section.openAll"],
            ] as const
          ).map(([action, name]) =>
            make({
              id: `fold:${action}`,
              group,
              label: t(name),
              shortcut: action === "toggle" ? foldShortcutLabel(PLATFORM, t) : undefined,
              run: () => {
                fold(action);
              },
            }),
          )),
      ...entries.map(({ line, text }) =>
        make({
          id: `heading:${String(line)}`,
          group,
          label: t("palette.goTo", { name: text }),
          typedOnly: true,
          run: () => {
            sections.jump(line);
          },
        }),
      ),
    ];
  }

  function places(): PaletteCommand[] {
    const names = {
      day: "day.today",
      calendar: "calendar.title",
      tasks: "tasks.title",
      ask: "ask.title",
      later: "later.title",
      archive: "archive.title",
      trash: "notes.trash",
      locked: "locked.title",
    } as const;
    return [
      ...m.scopeEntries.map((entry) =>
        make({
          id: entry.path === null ? "scope:all" : `scope:${entry.path}`,
          group: "general",
          label: t("palette.goTo", { name: entry.label }),
          run: () => {
            m.goToEntry(entry);
          },
        }),
      ),
      ...(["day", "calendar", "tasks", "ask", "later", "archive", "trash", "locked"] as const).map(
        (place) =>
          make({
            id: `place:${place}`,
            group: "general",
            label: t("palette.goTo", { name: t(names[place]) }),
            run: () => {
              m.openPlace(place);
            },
          }),
      ),
    ];
  }
}
