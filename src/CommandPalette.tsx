// The command search (ADR 0059): one field for everything the notes area can do, a native modal
// <dialog> near the top of the window. The focus stays in the field (an ARIA combobox) while the
// arrows, Home and End move the choice in the list; Enter runs it, Escape closes. What fits a
// typed text and in which order is commandSearch.ts, what can be run is paletteCommands.tsx.
//
// A command runs once the search is gone and the focus is back where it was, the cursor in the
// note included: it finds the window as a menu would leave it. When what it was opened for goes
// away meanwhile (another note, another view), the search closes and runs nothing.

import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import {
  isBlank,
  movedChoice,
  sectionsFor,
  type CommandGroup,
  type Section,
} from "./commandSearch";
import { swallowRepeats } from "./heldKey";
import { rememberCommand, session } from "./hubSession";
import type { Translate } from "./i18n";
import { CheckIcon, SearchIcon } from "./icons";
import type { Look } from "./looks";
import type { PaletteCommand } from "./paletteCommands";
import { currentPlatform, endsComposition, matchPaletteKey } from "./shortcuts";

/** Longer than any command's name; keeps a pasted text from being compared word by word. */
const MAX_TYPED = 80;

export function CommandPalette({
  t,
  look,
  subject,
  noteTitle,
  commands,
  restoreFocus,
  onClose,
}: {
  t: Translate;
  look: Look;
  /** The view and the note the commands are for: the search closes when this changes. */
  subject: string;
  /** The open note's title, in the heading above its commands. */
  noteTitle: string;
  /** Built while the search renders, so the list always shows the current state. */
  commands: () => readonly PaletteCommand[];
  /** Where the focus goes when the element that had it is gone. */
  restoreFocus: () => void;
  onClose: () => void;
}) {
  const id = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  /** As it was on opening: the list does not jump while a command is being chosen. */
  const [recent] = useState(session.commands);

  const groupNames: Record<CommandGroup, string> = {
    note: t("palette.note"),
    general: t("palette.general"),
  };
  const find = (typed: string) => sectionsFor(commands(), typed, recent, groupNames);
  const firstOf = (typed: string) => find(typed)[0]?.items[0]?.id ?? null;
  /**
   * The chosen command by its ID, the first one too: a list that changes meanwhile (a draft becomes
   * a note) keeps the choice, and Enter never runs what only moved into its place.
   */
  const [chosen, setChosen] = useState(() => firstOf(""));
  const sections = find(query);
  const rows = sections.flatMap((section) => section.items);
  const index = rows.findIndex((row) => row.id === chosen);
  const current = rows[index];
  const optionId = (command: PaletteCommand) => `${id}-${String(rows.indexOf(command))}`;

  const [openedFor] = useState(subject);
  /** Closed because something else shows now: the focus stays out of it. */
  const overtaken = useRef(false);
  useLayoutEffect(() => {
    if (subject === openedFor) return;
    overtaken.current = true;
    onClose();
  }, [subject, openedFor, onClose]);

  const restoreRef = useRef(restoreFocus);
  useEffect(() => {
    restoreRef.current = restoreFocus;
  });
  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    field.current?.focus();
    return () => {
      // What the person is still typing must not land in another note, nor press its buttons.
      if (overtaken.current) return;
      if (before instanceof HTMLElement && before.isConnected && before !== document.body) {
        before.focus({ preventScroll: true });
      }
      // Gone, or hidden with the sidebar.
      const active = document.activeElement;
      if (active === null || active === document.body) restoreRef.current();
    };
  }, []);

  const run = (command: PaletteCommand) => {
    // Deleting is never one Enter away in an empty field.
    if (command.danger !== true && command.typedOnly !== true) rememberCommand(command.id);
    onClose();
    requestAnimationFrame(command.run);
  };

  const onKeyDown = (event: React.KeyboardEvent) => {
    // The window's keys (levels, sidebar) are not for the notes behind the search.
    event.stopPropagation();
    // While a word is being composed (Japanese, Chinese) every key belongs to it.
    if (endsComposition(event.nativeEvent)) {
      // The dialog would close by itself on this Escape.
      if (event.key === "Escape") event.preventDefault();
      return;
    }
    if (event.key === "Tab") {
      event.preventDefault();
      return;
    }
    const key = matchPaletteKey(event.nativeEvent);
    if (key === null) return;
    event.preventDefault();
    if (key === "close") {
      swallowRepeats(event.nativeEvent);
      onClose();
      return;
    }
    if (key === "run") {
      if (event.repeat || current === undefined) return;
      swallowRepeats(event.nativeEvent);
      run(current);
      return;
    }
    const next = rows[movedChoice(index, rows.length, key)];
    if (next === undefined) return;
    setChosen(next.id);
    if (next === rows[0]) list.current?.scrollTo({ top: 0 });
    else document.getElementById(optionId(next))?.scrollIntoView({ block: "nearest" });
  };

  const heading = (kind: Section<PaletteCommand>["kind"]) => {
    if (kind === "recent") return t("palette.recent");
    return kind === "note" ? t("palette.noteNamed", { title: noteTitle }) : groupNames[kind];
  };
  const mac = currentPlatform() === "mac";

  return (
    <dialog
      ref={dialog}
      className="command-palette"
      data-look={look}
      aria-label={t("palette.placeholder")}
      onKeyDown={onKeyDown}
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        // A click on the backdrop (outside the box) closes it.
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        className="command-box"
        // The focus stays in the field, wherever in the box a press lands. The list's scrollbar
        // works all the same: the browser moves it before this counts.
        onMouseDown={(event) => {
          if (event.target !== field.current) event.preventDefault();
        }}
      >
        <div className="command-field">
          <SearchIcon size={18} />
          <input
            ref={field}
            type="text"
            role="combobox"
            aria-expanded={rows.length > 0}
            aria-controls={`${id}-list`}
            aria-autocomplete="list"
            aria-activedescendant={current === undefined ? undefined : optionId(current)}
            aria-label={t("palette.placeholder")}
            placeholder={t("palette.placeholder")}
            value={query}
            maxLength={MAX_TYPED}
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            onChange={(event) => {
              setQuery(event.target.value);
              setChosen(firstOf(event.target.value));
              list.current?.scrollTo({ top: 0 });
            }}
          />
        </div>
        <div
          ref={list}
          className="command-list"
          id={`${id}-list`}
          role="listbox"
          aria-label={t("palette.placeholder")}
          tabIndex={-1}
          hidden={rows.length === 0}
        >
          {sections.map(({ kind, items }) => (
            <div key={kind} role="group" aria-labelledby={`${id}-${kind}`}>
              <p className="command-heading" id={`${id}-${kind}`} role="presentation">
                {heading(kind)}
              </p>
              {items.map((command) => (
                <div
                  key={command.id}
                  id={optionId(command)}
                  className={command.danger === true ? "command-row danger" : "command-row"}
                  role="option"
                  aria-selected={command === current}
                  aria-checked={command.checked}
                  data-command={command.id}
                  // Only a mouse that moves chooses: a list scrolling under it does not.
                  onMouseMove={() => {
                    if (command !== current) setChosen(command.id);
                  }}
                  onClick={() => {
                    run(command);
                  }}
                >
                  <span className="command-icon" aria-hidden="true">
                    {command.icon}
                  </span>
                  <span className="command-label">{command.label}</span>
                  {command.checked === true && (
                    <span className="command-check" aria-hidden="true">
                      <CheckIcon size={14} />
                    </span>
                  )}
                  {command.shortcut !== undefined && (
                    <kbd className="menu-shortcut">{command.shortcut}</kbd>
                  )}
                </div>
              ))}
            </div>
          ))}
        </div>
        {/* Always there, so a screen reader hears it when the text comes. */}
        <p className="command-none" role="status">
          {rows.length === 0 && !isBlank(query) ? t("palette.none", { query: query.trim() }) : ""}
        </p>
        <p className="command-foot" aria-hidden="true">
          {t("palette.hint", {
            enter: mac ? "↩" : t("key.enter"),
            escape: mac ? "esc" : t("key.escape"),
          })}
        </p>
      </div>
    </dialog>
  );
}
