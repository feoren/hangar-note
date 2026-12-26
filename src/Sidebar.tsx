// The one navigation of the notes area, the same in every look (ADR 0004). At the top, as in
// Hangar, the app menu (the three lines), the logo and the name with the version, and at the right
// end "Update" while an update waits (UpdatePillButton.tsx); a line across the whole sidebar below.
// Where that line meets the sidebar's right edge sits Hangar's round button
// that folds the sidebar away and back (Ctrl+Shift+S, EdgeToggle below; NotesArea.tsx places it).
// Under it the three levels ("Private", "Project", "Team", LevelBar.tsx), then "All notes",
// the project folders by their name (choosing one shows it in the "Project" level; the section is
// called "Project folders" so it never reads as a second "Project", and Hangar's small logo beside
// its heading says they are Hangar's projects, ADR 0013), the person's own categories as
// pills (ADR 0011: a click filters, a note row dropped on one files it there, "+" adds one), the
// colors as one row of dots that filter (sidebarColors.ts, ADR 0040), and fixed at the bottom, behind
// a line, one row of icon buttons
// without text (the name is their label and tooltip): "Recently deleted", "Settings" and the switch
// between light and dark (on is dark; it saves the opposite of the shown theme outright, the
// settings page keeps "Same as system"). The current place is marked (`aria-current`). The arrow
// keys, Home and End move between the entries, the row's buttons included (one Tab stop for all of
// them; Up and Left go back, Down and Right go on, so in the bottom row the arrows point where they
// move, shortcuts.ts). Below NAV_MIN_WIDTH the sidebar opens over the notes instead,
// and choosing a place closes it.

import { useEffect, useRef, useState, type ReactNode } from "react";

import { AppMenu, type AppMenuGroup } from "./AppMenu";
import { FamilyLogo } from "./FamilyLogo";
import { categoryNameProblem, MAX_CATEGORY_NAME_LENGTH, type NameProblem } from "./categories";
import {
  defaultColorName,
  colorName,
  MAX_COLOR_NAME_LENGTH,
  swatchVariables,
  type NoteColor,
} from "./colors";
import {
  AppLogo,
  ArchiveIcon,
  CheckIcon,
  ChevronDownIcon,
  FolderIcon,
  GearIcon,
  MoonIcon,
  NotesIcon,
  PlusIcon,
  SunIcon,
  CalendarIcon,
  SparkleIcon,
  LaterIcon,
  TasksIcon,
  TodayIcon,
  TrashIcon,
  AlertIcon,
  LockIcon,
} from "./icons";
import { useLockedView } from "./LockedPage";
import { lockedNotices, needsLook } from "./lockedTexts";
import { LevelBar } from "./LevelBar";
import {
  matchCategoryShortcut,
  matchColorRowShortcut,
  leavesPage,
  sidebarShortcutLabel,
  sidebarTarget,
  endsComposition,
} from "./shortcuts";
import { colorDots, type ColorDot } from "./sidebarColors";
import { SavedSearchList } from "./SavedSearchList";
import { UpdatePillButton } from "./UpdatePillButton";
import { PLATFORM, type NotesModel, type ScopeEntry } from "./useNotesArea";
import { APP_VERSION, versionParts } from "./version";

/**
 * The round button on the sidebar's edge, as in Hangar: a small circle with a chevron on the
 * crossing of the sidebar's right edge and the line below its head (styles.css). `open`: the
 * sidebar beside it is shown, the chevron points left (fold away); otherwise it points right.
 */
export function EdgeToggle({
  open,
  label,
  keys,
  controls,
  dialog = false,
  expanded = open,
  focusId,
  inert,
  onToggle,
}: {
  open: boolean;
  label: string;
  /** The shortcut for the tooltip ("Strg+Umschalt+S"). */
  keys?: string;
  /** The sidebar's element id, while it is in the page. */
  controls?: string | undefined;
  /** Whether it opens the sidebar as a dialog over the notes (a narrow window). */
  dialog?: boolean;
  expanded?: boolean;
  focusId?: string;
  inert?: boolean;
  onToggle: (button: HTMLButtonElement) => void;
}) {
  return (
    <button
      type="button"
      className={open ? "edge-toggle" : "edge-toggle collapsed"}
      data-focus-id={focusId}
      aria-label={label}
      aria-expanded={expanded}
      aria-controls={controls}
      aria-haspopup={dialog ? "dialog" : undefined}
      title={keys === undefined ? label : `${label} (${keys})`}
      inert={inert}
      onClick={(event) => {
        onToggle(event.currentTarget);
      }}
    >
      <ChevronDownIcon size={12} />
    </button>
  );
}

/**
 * The sidebar. `overlay`: shown over the notes in a narrow window, as a modal dialog that
 * `onClose` closes (Escape, its round edge button, a click beside it, or a choice).
 */
export function Sidebar({
  m,
  id,
  menu,
  overlay = false,
  onClose,
}: {
  m: NotesModel;
  /** The element id the fold buttons name in `aria-controls`. */
  id?: string;
  /** The app menu's groups, built when it opens. */
  menu: () => AppMenuGroup[];
  overlay?: boolean;
  onClose?: () => void;
}) {
  const { t } = m;
  /** The whole sidebar: the entries of the roving focus lie in the list and in the bottom row. */
  const list = useRef<HTMLElement>(null);
  const currentKey = m.place ?? m.scopeEntries.find((entry) => m.isShownScope(entry))?.key ?? "all";
  /** The entry that takes the sidebar's one Tab stop: the last focused, else the current one. */
  const [tabKey, setTabKey] = useState<string | null>(null);
  const dots = useColorDots(m);
  const categoriesShown = !m.emptyMode;
  const categoryKeys = categoriesShown
    ? ["categories-new", ...m.categories.map((category) => `category:${category.id}`)]
    : [];
  const keys = [
    ...m.scopeEntries.map((entry) => entry.key),
    ...m.savedSearches.list.map((search) => `search:${search.id}`),
    ...categoryKeys,
    ...dots.map((dot) => `color:${dot.color}`),
    "day",
    "calendar",
    "tasks",
    "ask",
    "locked",
    "later",
    "archive",
    "trash",
    "settings",
    "theme",
  ];
  const stop = tabKey !== null && keys.includes(tabKey) ? tabKey : currentKey;
  const { number, beta } = versionParts(APP_VERSION);

  // Opened over the notes, the focus goes onto the current place.
  useEffect(() => {
    if (!overlay) return;
    list.current?.querySelector<HTMLElement>('[tabindex="0"][data-nav]')?.focus();
  }, [overlay]);

  const close = () => {
    onClose?.();
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLElement>) => {
    // The Escape that ends a composition in a name field comes up here as well.
    if (overlay && leavesPage(event.nativeEvent)) {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    const target = event.target;
    if (!(target instanceof HTMLElement) || !target.hasAttribute("data-nav")) return;
    const entries = Array.from(
      list.current?.querySelectorAll<HTMLElement>("[data-nav]") ?? [],
    ).filter((element) => !element.closest("[hidden]"));
    const next = sidebarTarget(event, entries.indexOf(target), entries.length);
    if (next === null) return;
    event.preventDefault();
    entries[next]?.focus();
  };

  /** One entry's focus and Tab stop (roving tab index). */
  const entryProps = (key: string) => ({
    "data-nav": key,
    tabIndex: key === stop ? 0 : -1,
    onFocus: () => {
      setTabKey(key);
    },
  });

  const area = (entry: ScopeEntry, icon: ReactNode) => {
    const current = m.place === null && m.isShownScope(entry);
    return (
      <li key={entry.key}>
        <button
          type="button"
          className="nav-item"
          aria-current={current ? "page" : undefined}
          title={entry.title}
          {...entryProps(entry.key)}
          onClick={() => {
            m.goToEntry(entry);
            close();
          }}
        >
          {icon}
          <span className="nav-label">{entry.label}</span>
          {entry.count !== undefined && <span className="nav-count">{entry.count}</span>}
        </button>
      </li>
    );
  };

  const main = m.scopeEntries.filter((entry) => entry.group === "main");
  const projects = m.scopeEntries.filter((entry) => entry.group === "project");

  return (
    <nav
      id={id}
      className={overlay ? "nav nav-overlay" : "nav"}
      aria-label={t("notes.scopes")}
      ref={list}
      onKeyDown={onKeyDown}
    >
      <div className="nav-head">
        <AppMenu groups={menu} label={t("menu.label")} />
        <span className="brand" title={`${t("app.name")} ${number}`}>
          <AppLogo />
          <span className="brand-name">{t("app.name")}</span>
          <span className="brand-version">
            {number}
            {beta && <span className="beta-badge">{t("version.beta")}</span>}
          </span>
        </span>
        <UpdatePillButton place="sidebar" />
      </div>

      <div className="nav-levels">
        <LevelBar m={m} onChosen={close} />
      </div>

      <div className="nav-scroll">
        <ul className="nav-list">
          {main.map((entry) => area(entry, <NotesIcon size={16} />))}
          {/* "Today" and the calendar (ADR 0062), places like the open tasks. "day", since "today"
              names the list's button for the note of today. */}
          {(["day", "calendar"] as const).map((name) => (
            <li key={name}>
              <button
                type="button"
                className="nav-item"
                data-focus-id={name}
                aria-current={m.place === name ? "page" : undefined}
                {...entryProps(name)}
                onClick={() => {
                  m.openPlace(name);
                  close();
                }}
              >
                {name === "day" ? <TodayIcon size={16} /> : <CalendarIcon size={16} />}
                <span className="nav-label">
                  {t(name === "day" ? "day.today" : "calendar.title")}
                </span>
              </button>
            </li>
          ))}
          {/* The open tasks of what the list shows (ADR 0016), a place like the trash. */}
          <li>
            <button
              type="button"
              className="nav-item"
              data-focus-id="tasks"
              aria-current={m.place === "tasks" ? "page" : undefined}
              title={t("tasks.scope", { scope: m.shownScopeLabel })}
              {...entryProps("tasks")}
              onClick={() => {
                m.openPlace("tasks");
                close();
              }}
            >
              <TasksIcon size={16} />
              <span className="nav-label">{t("tasks.title")}</span>
            </button>
          </li>
          {/* Questions over all private notes (ADR 0070). */}
          <li>
            <button
              type="button"
              className="nav-item"
              data-focus-id="ask"
              aria-current={m.place === "ask" ? "page" : undefined}
              {...entryProps("ask")}
              onClick={() => {
                m.openPlace("ask");
                close();
              }}
            >
              <SparkleIcon size={16} />
              <span className="nav-label">{t("ask.title")}</span>
            </button>
          </li>
          <li>
            <LockedEntry m={m} entryProps={entryProps("locked")} onOpened={close} />
          </li>
        </ul>

        {projects.length > 0 && (
          <>
            {/* The folders of Hangar's projects: Hangar's logo says where they come from. */}
            <p className="nav-section">
              <span className="nav-section-label" id="nav-projects">
                {t("nav.projects")}
              </span>
              <FamilyLogo app="hangar" size={14} label={t("nav.fromHangar")} />
            </p>
            <ul className="nav-list" aria-labelledby="nav-projects">
              {projects.map((entry) => area(entry, <FolderIcon size={16} />))}
            </ul>
          </>
        )}

        {!m.emptyMode && m.savedSearches.list.length > 0 && (
          <SavedSearchList m={m} entryProps={entryProps} list={list} onOpened={close} />
        )}

        {categoriesShown && <CategoryList m={m} entryProps={entryProps} list={list} />}

        {dots.length > 0 && <ColorDots m={m} dots={dots} entryProps={entryProps} list={list} />}
      </div>

      {/* Outside the scrolling list: it stays at the bottom and its line runs edge to edge. */}
      <ul className="nav-foot">
        <li>
          <button
            type="button"
            className="icon-button nav-foot-button"
            data-focus-id="later"
            aria-current={m.place === "later" ? "page" : undefined}
            aria-label={t("later.title")}
            title={t("later.title")}
            {...entryProps("later")}
            onClick={() => {
              m.openPlace("later");
              close();
            }}
          >
            <LaterIcon size={16} />
          </button>
        </li>
        <li>
          <button
            type="button"
            className="icon-button nav-foot-button"
            data-focus-id="archive"
            aria-current={m.place === "archive" ? "page" : undefined}
            aria-label={t("archive.title")}
            title={t("archive.title")}
            {...entryProps("archive")}
            onClick={() => {
              m.openPlace("archive");
              close();
            }}
          >
            <ArchiveIcon size={16} />
          </button>
        </li>
        <li>
          <button
            type="button"
            className="icon-button nav-foot-button"
            data-focus-id="trash"
            aria-current={m.place === "trash" ? "page" : undefined}
            aria-label={t("notes.trash")}
            title={t("notes.trash")}
            {...entryProps("trash")}
            onClick={() => {
              m.openPlace("trash");
              close();
            }}
          >
            <TrashIcon size={16} />
          </button>
        </li>
        <li>
          <button
            type="button"
            className="icon-button nav-foot-button"
            data-focus-id="settings"
            aria-current={m.place === "settings" ? "page" : undefined}
            aria-label={t("notes.settings")}
            title={t("notes.settings")}
            {...entryProps("settings")}
            onClick={() => {
              m.openPlace("settings");
              close();
            }}
          >
            <GearIcon size={16} />
          </button>
        </li>
        <li>
          {/* Stays open over the notes: the change shows at once, nothing to close for. */}
          <button
            type="button"
            className="icon-button nav-foot-button"
            role="switch"
            aria-checked={m.theme === "dark"}
            aria-label={t("nav.darkTheme")}
            title={t("nav.darkTheme")}
            {...entryProps("theme")}
            onClick={m.toggleTheme}
          >
            {m.theme === "dark" ? <MoonIcon size={16} /> : <SunIcon size={16} />}
          </button>
        </li>
      </ul>
      {/* Over the notes the sidebar brings its own: the one beside the notes waits behind it. */}
      {overlay && (
        <EdgeToggle
          open
          label={t("nav.close")}
          keys={sidebarShortcutLabel(PLATFORM, t)}
          onToggle={close}
        />
      )}
    </nav>
  );
}

/**
 * The colors' dots. The counts are those of the shown list (what the filter filters); while a list
 * or a search is still on its way, the last known counts stay, so the row never flickers away and
 * back.
 */
function useColorDots(m: NotesModel): ColorDot[] {
  const known = m.list !== null && (!m.searching || m.shownHits !== null);
  const countsKey = known ? JSON.stringify(Array.from(m.counts)) : null;
  const [last, setLast] = useState<{ key: string | null; counts: ReadonlyMap<NoteColor, number> }>(
    () => ({ key: countsKey, counts: known ? m.counts : new Map() }),
  );
  // Taken over while rendering (React's pattern for state that follows a prop), not in an effect.
  if (countsKey !== null && countsKey !== last.key) setLast({ key: countsKey, counts: m.counts });
  return m.emptyMode
    ? []
    : colorDots(countsKey !== null ? m.counts : last.counts, m.colors, m.ownColors);
}

/**
 * The colors (ADR 0040, 0041): one row of dots, each a filter; several can be chosen. The name and the
 * count are its tooltip and its accessible name. A chosen dot has a ring and a check mark, one no
 * shown note uses is smaller. A double click or F2 renames a color in a field below the row, a right
 * click or the menu keys open its menu.
 */
function ColorDots({
  m,
  dots,
  entryProps,
  list,
}: {
  m: NotesModel;
  dots: readonly ColorDot[];
  entryProps: EntryProps;
  list: React.RefObject<HTMLElement | null>;
}) {
  const { t } = m;
  const renaming = m.renamingColor;

  /** Back onto the color's dot after renaming it with the keyboard. */
  const focusDot = (color: NoteColor) => {
    requestAnimationFrame(() => {
      list.current?.querySelector<HTMLElement>(`[data-nav="color:${color}"]`)?.focus();
    });
  };

  return (
    <>
      <div className="nav-section-row">
        <p className="nav-section" id="nav-colors">
          <span className="nav-section-label">{t("notes.colors")}</span>
        </p>
        {/* Kept in place while nothing is chosen, so choosing moves nothing. */}
        <button
          type="button"
          className="link-button nav-clear"
          aria-describedby="nav-colors"
          hidden={m.colors.size === 0}
          title={t("nav.colorsClear")}
          onClick={m.clearColors}
        >
          {t("nav.colorsClear")}
        </button>
      </div>
      <div className="nav-colors-room">
        <ul className="nav-colors" aria-labelledby="nav-colors">
          {dots.map(({ color, count }) => {
            const on = m.colors.has(color);
            const named = t("nav.colorNotes", { name: colorName(color, m.colorNames, t), count });
            return (
              <li key={color}>
                <button
                  type="button"
                  className={count === 0 ? "nav-color unused" : "nav-color"}
                  aria-pressed={on}
                  aria-label={on ? `${named}, ${t("nav.colorFilterOn")}` : named}
                  title={m.renamable(color) ? `${named}\n${t("nav.colorRenameHint")}` : named}
                  {...entryProps(`color:${color}`)}
                  onClick={() => {
                    m.toggleColor(color);
                    // A color filters the notes: from the trash or the settings, it leads back.
                    if (m.place !== null) m.goTo(m.shownScope);
                  }}
                  onDoubleClick={() => {
                    m.setRenamingColor(color);
                  }}
                  onContextMenu={(event) => {
                    event.preventDefault();
                    m.openColorMenu(color, event.currentTarget, {
                      x: event.clientX,
                      y: event.clientY,
                    });
                  }}
                  onKeyDown={(event) => {
                    const action = matchColorRowShortcut(event);
                    if (action === null) return;
                    event.preventDefault();
                    if (action === "rename") m.setRenamingColor(color);
                    else m.openColorMenu(color, event.currentTarget);
                  }}
                >
                  <span className="nav-color-dot" style={swatchVariables(color, m.theme)}>
                    {on && <CheckIcon size={12} />}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      </div>
      {renaming !== null && (
        <ColorRename
          key={renaming}
          m={m}
          color={renaming}
          name={colorName(renaming, m.colorNames, t)}
          onDone={(refocus) => {
            m.setRenamingColor(null);
            if (refocus) focusDot(renaming);
          }}
        />
      )}
    </>
  );
}

/**
 * A color's name edited in place: Enter saves, Escape keeps the old name, leaving the field saves
 * as well. A blank name, or the color's own name in the UI language, gives that name back.
 */
function ColorRename({
  m,
  color,
  name,
  onDone,
}: {
  m: NotesModel;
  color: NoteColor;
  name: string;
  /** `refocus`: finished with the keyboard, the dot takes the focus back. */
  onDone: (refocus: boolean) => void;
}) {
  const { t } = m;
  const done = useRef(false);
  const defaultName = defaultColorName(color, t);

  const finish = (value: string | null, refocus: boolean) => {
    if (done.current) return;
    done.current = true;
    if (value !== null) m.renameColor(color, value.trim() === defaultName ? "" : value);
    onDone(refocus);
  };

  return (
    <div className="nav-color-rename">
      <span className="nav-color-dot" style={swatchVariables(color, m.theme)} aria-hidden="true" />
      <input
        className="nav-rename"
        type="text"
        defaultValue={name}
        placeholder={defaultName}
        aria-label={t("settings.colorNameOf", { color: defaultName })}
        maxLength={MAX_COLOR_NAME_LENGTH}
        autoComplete="off"
        spellCheck={false}
        // The person just chose to rename the color.
        autoFocus
        onFocus={(event) => {
          event.currentTarget.select();
        }}
        onKeyDown={(event) => {
          if (endsComposition(event.nativeEvent)) return;
          if (event.key === "Enter") {
            event.preventDefault();
            finish(event.currentTarget.value, true);
          } else if (event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            finish(null, true);
          }
        }}
        onBlur={(event) => {
          finish(event.currentTarget.value, false);
        }}
      />
    </div>
  );
}

type EntryProps = (key: string) => {
  "data-nav": string;
  tabIndex: number;
  onFocus: () => void;
};

/**
 * The categories (ADR 0011): a heading with "Clear filter" and "+", then one pill per category in
 * its order. A click filters, a note row dropped on a pill files the note there (each pill is a
 * drop target, outlined while a row is dragged), a double click or F2 renames it in place, a right
 * click or the menu keys open its menu. While the notes are read only, everything stays visible
 * and every change says why it cannot happen.
 */
function CategoryList({
  m,
  entryProps,
  list,
}: {
  m: NotesModel;
  entryProps: EntryProps;
  list: React.RefObject<HTMLElement | null>;
}) {
  const { t } = m;
  // A pane whose note the list does not have goes to another pane only.
  const dragging = m.drag !== null && m.drag.what.row !== null;

  /** Back onto a pill (or the "+") after its field closed with the keyboard. */
  const focusEntry = (key: string) => {
    requestAnimationFrame(() => {
      list.current?.querySelector<HTMLElement>(`[data-nav="${key}"]`)?.focus();
    });
  };

  return (
    <>
      <div className="nav-section-row">
        <p className="nav-section" id="nav-categories">
          <span className="nav-section-label">{t("categories.heading")}</span>
        </p>
        <span className="nav-section-tools">
          {/* Only while a category is chosen: the "+" stays at the end either way. */}
          {m.chosenCategories.size > 0 && (
            <button
              type="button"
              className="link-button nav-clear"
              aria-describedby="nav-categories"
              onClick={m.clearCategories}
            >
              {t("nav.colorsClear")}
            </button>
          )}
          <button
            type="button"
            className="icon-button nav-add"
            aria-label={t("categories.new")}
            title={m.writable ? t("categories.new") : t("categories.readOnly")}
            aria-disabled={m.writable ? undefined : true}
            {...entryProps("categories-new")}
            onClick={m.startNewCategory}
          >
            <PlusIcon size={14} />
          </button>
        </span>
      </div>
      {m.categories.length === 0 && m.editingCategory !== "new" && (
        <p className="nav-hint">{t("categories.empty")}</p>
      )}
      {(m.categories.length > 0 || m.editingCategory === "new") && (
        <ul className="nav-pills" aria-labelledby="nav-categories">
          {m.categories.map((category) => {
            const key = `category:${category.id}`;
            if (m.editingCategory === category.id) {
              return (
                <li key={category.id}>
                  <CategoryField
                    m={m}
                    except={category.id}
                    initial={category.name}
                    label={t("categories.nameOf", { name: category.name })}
                    color={category.color}
                    onDone={(value, refocus) => {
                      m.setEditingCategory(null);
                      if (value !== null) m.renameCategory(category.id, value);
                      if (refocus) focusEntry(key);
                    }}
                  />
                </li>
              );
            }
            const on = m.chosenCategories.has(category.id);
            const count = m.categoryNotes.get(category.id) ?? 0;
            const label = [
              t("nav.colorNotes", { name: category.name, count }),
              ...(on ? [t("nav.colorFilterOn")] : []),
            ].join(", ");
            const over = m.drag?.over === category.id;
            const className = [
              "nav-pill",
              ...(dragging ? ["drop-ready"] : []),
              ...(over ? ["drop-over"] : []),
            ].join(" ");
            return (
              <li key={category.id}>
                <button
                  type="button"
                  className={className}
                  aria-pressed={on}
                  aria-label={label}
                  title={`${category.name}\n${t("categories.hint")}`}
                  data-category-drop={category.id}
                  {...entryProps(key)}
                  onClick={() => {
                    m.toggleCategory(category.id);
                    // A category filters the notes: from the trash or the settings, it leads back.
                    if (m.place !== null) m.goTo(m.shownScope);
                  }}
                  onDoubleClick={() => {
                    m.startRenameCategory(category.id);
                  }}
                  onContextMenu={(event) => {
                    event.preventDefault();
                    m.openCategoryMenu(category.id, event.currentTarget, {
                      x: event.clientX,
                      y: event.clientY,
                    });
                  }}
                  onKeyDown={(event) => {
                    const action = matchCategoryShortcut(event);
                    if (action === null) return;
                    event.preventDefault();
                    if (action === "rename") m.startRenameCategory(category.id);
                    else m.openCategoryMenu(category.id, event.currentTarget);
                  }}
                >
                  <span
                    className="nav-pill-dot"
                    style={swatchVariables(category.color, m.theme)}
                    aria-hidden="true"
                  />
                  <span className="nav-pill-label">{category.name}</span>
                  {count > 0 && (
                    <span className="nav-pill-count" aria-hidden="true">
                      {count}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
          {m.editingCategory === "new" && (
            <li>
              <CategoryField
                m={m}
                except={null}
                initial=""
                label={t("categories.newName")}
                color={null}
                onDone={(value, refocus) => {
                  m.setEditingCategory(null);
                  if (value !== null) m.addCategory(value);
                  if (refocus) focusEntry("categories-new");
                }}
              />
            </li>
          )}
        </ul>
      )}
    </>
  );
}

/** The sentence for a name the backend would refuse. */
function problemText(m: NotesModel, problem: NameProblem): string {
  return problem === "exists" ? m.t("categories.exists") : m.t("notes.invalidTitle");
}

/**
 * A category's name typed in place, shaped like a pill: Enter saves, Escape keeps what was there,
 * leaving the field saves a usable name and drops anything else. A name in use stays in the field
 * on Enter with one sentence below it; an empty one closes the field and changes nothing.
 */
function CategoryField({
  m,
  except,
  initial,
  label,
  color,
  onDone,
}: {
  m: NotesModel;
  /** The category being renamed, `null` for a new one. */
  except: string | null;
  initial: string;
  label: string;
  color: NoteColor | null;
  /** `value`: the name to save, `null` for none; `refocus`: finished with the keyboard. */
  onDone: (value: string | null, refocus: boolean) => void;
}) {
  const done = useRef(false);
  const [problem, setProblem] = useState<NameProblem | null>(null);
  const errorId = `category-field-error-${except ?? "new"}`;

  const finish = (value: string | null, refocus: boolean) => {
    if (done.current) return;
    done.current = true;
    onDone(value, refocus);
  };

  return (
    <span className="nav-pill-edit">
      <span className="nav-pill nav-pill-field">
        {color !== null && (
          <span
            className="nav-pill-dot"
            style={swatchVariables(color, m.theme)}
            aria-hidden="true"
          />
        )}
        <input
          className="nav-pill-input"
          type="text"
          defaultValue={initial}
          placeholder={m.t("categories.new")}
          aria-label={label}
          aria-invalid={problem !== null && problem !== "empty"}
          aria-describedby={problem !== null && problem !== "empty" ? errorId : undefined}
          maxLength={MAX_CATEGORY_NAME_LENGTH}
          autoComplete="off"
          spellCheck={false}
          // The field replaces the "+" or the pill the person just chose.
          autoFocus
          onFocus={(event) => {
            event.currentTarget.select();
          }}
          onChange={() => {
            setProblem(null);
          }}
          onKeyDown={(event) => {
            if (endsComposition(event.nativeEvent)) return;
            if (event.key === "Enter") {
              event.preventDefault();
              const value = event.currentTarget.value;
              const found = categoryNameProblem(value, m.categories, except);
              if (found === "empty") finish(null, true);
              else if (found !== null) setProblem(found);
              else finish(value, true);
            } else if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              finish(null, true);
            }
          }}
          onBlur={(event) => {
            const value = event.currentTarget.value;
            finish(categoryNameProblem(value, m.categories, except) === null ? value : null, false);
          }}
        />
      </span>
      {problem !== null && problem !== "empty" && (
        <span className="nav-field-error" id={errorId} role="alert">
          {problemText(m, problem)}
        </span>
      )}
    </span>
  );
}

/** "Locked notes" with how many there are, and a mark while something there needs a look. */
export function LockedEntry({
  m,
  entryProps,
  onOpened,
}: {
  m: Pick<NotesModel, "t" | "locked" | "place" | "openPlace">;
  entryProps: { "data-nav": string; tabIndex: number; onFocus: () => void };
  onOpened: () => void;
}) {
  const { t } = m;
  const { status, session, outcome, remains } = useLockedView(m.locked);
  const look =
    status !== null &&
    needsLook(lockedNotices({ status, open: session !== null, outcome, remains }));
  return (
    <button
      type="button"
      className="nav-item"
      data-focus-id="locked"
      aria-current={m.place === "locked" ? "page" : undefined}
      {...entryProps}
      onClick={() => {
        m.openPlace("locked");
        onOpened();
      }}
    >
      <LockIcon size={16} />
      <span className="nav-label">{t("locked.title")}</span>
      {look && (
        <span className="nav-look" title={t("locked.look")}>
          <AlertIcon size={14} />
          <span className="sr-only">{t("locked.look")}</span>
        </span>
      )}
      {status !== null && status.notes > 0 && <span className="nav-count">{status.notes}</span>}
    </button>
  );
}
