// "Keyboard shortcuts" from the app menu's Help: the keys that matter, in a small modal dialog
// (the native <dialog>: Escape closes it and the focus stays inside). The focus goes back to where
// it was when it closes. The hangar look shows the same list while there are no notes. Every key
// comes from shortcuts.ts, the module that also binds it.

import { useEffect, useRef, type ReactNode } from "react";

import type { Translate } from "./i18n";
import { CloseIcon } from "./icons";
import type { ShortcutState } from "./api";
import {
  clipboardNoteShortcutLabel,
  screenClipShortcutLabel,
  inboxShortcutLabel,
  previewLinkShortcutLabel,
  dictationKeyName,
  followLinkLabels,
  levelShortcutLabel,
  moveShortcutLabel,
  paletteShortcutLabels,
  newNoteShortcutLabel,
  printShortcutLabel,
  quickSearchShortcutLabel,
  selectionKeyLabels,
  chatShortcutLabel,
  findShortcutLabel,
  besideLabels,
  focusShortcutLabel,
  paneShortcutLabel,
  foldShortcutLabel,
  shortcutLabel,
  tableBarShortcutLabel,
  textSizeShortcutLabel,
  sidebarShortcutLabel,
  type DictationKey,
} from "./shortcuts";
import { useDictationView } from "./useDictation";
import { PLATFORM, type NotesModel } from "./useNotesArea";

/**
 * The keys and what they do. `keys` is `null` for a combination that is off; `state` says why a
 * combination does not work here (another program holds it, the desktop has no such function or
 * delivers it unreliably), so it is not shown as a key to press.
 */
export interface KeyEntry {
  keys: string | null;
  label: string;
  state?: string | undefined;
}

/**
 * A combination for the whole system as the settings have it: none where the backend has none,
 * "Off" while off, and why it does not work (or not reliably) where another program holds it or
 * the desktop cannot deliver it.
 */
function anywhereEntry(
  keys: string | null | undefined,
  state: ShortcutState | undefined,
  label: string,
  hints: { taken: string; unavailable: string; unreliable: string },
): KeyEntry[] {
  if (keys === undefined) return [];
  const shown =
    keys === null
      ? undefined
      : state === "taken"
        ? hints.taken
        : state === "unavailable"
          ? hints.unavailable
          : state === "unreliable"
            ? hints.unreliable
            : undefined;
  return [{ keys, label, state: shown }];
}

/** What [`keyList`] reads of the notes area. */
export type KeyListModel = Pick<
  NotesModel,
  | "t"
  | "quickKeys"
  | "newNoteShortcut"
  | "newNoteShortcutState"
  | "quickSearchShortcut"
  | "quickSearchShortcutState"
  | "clipboardNoteShortcut"
  | "clipboardNoteShortcutState"
  | "screenClipShortcut"
  | "screenClipShortcutState"
  | "inboxShortcut"
  | "inboxShortcutState"
>;

/** The keys and what they do, in the order they matter to someone new. */
export function keyList(m: KeyListModel, dictation: DictationKey | null = null): KeyEntry[] {
  const { t } = m;
  const hints = {
    taken: t("keys.newAnywhereTaken"),
    unavailable: t("keys.notAvailable"),
    unreliable: t("keys.unreliable"),
  };
  // The new note, the quick search and the note from the clipboard anywhere (ADR 0012, ADR 0017).
  const anywhere: KeyEntry[] = [
    ...anywhereEntry(
      m.newNoteShortcut === undefined
        ? undefined
        : newNoteShortcutLabel(m.newNoteShortcut, PLATFORM, t),
      m.newNoteShortcutState,
      t("keys.newAnywhere"),
      hints,
    ),
    ...anywhereEntry(
      m.quickSearchShortcut === undefined
        ? undefined
        : quickSearchShortcutLabel(m.quickSearchShortcut, PLATFORM, t),
      m.quickSearchShortcutState,
      t("keys.quickSearch"),
      hints,
    ),
    ...anywhereEntry(
      m.clipboardNoteShortcut === undefined
        ? undefined
        : clipboardNoteShortcutLabel(m.clipboardNoteShortcut, PLATFORM, t),
      m.clipboardNoteShortcutState,
      t("keys.clipboardNote"),
      hints,
    ),
    ...anywhereEntry(
      PLATFORM !== "windows" || m.screenClipShortcut === undefined
        ? undefined
        : screenClipShortcutLabel(m.screenClipShortcut, PLATFORM, t),
      m.screenClipShortcutState,
      t("keys.screenClip"),
      hints,
    ),
    ...anywhereEntry(
      m.inboxShortcut === undefined ? undefined : inboxShortcutLabel(m.inboxShortcut, PLATFORM, t),
      m.inboxShortcutState,
      t("keys.inbox"),
      hints,
    ),
  ];
  const fixed = (keys: string, label: string): KeyEntry => ({ keys, label });
  const follow = followLinkLabels(PLATFORM, t);
  // Choosing several notes in the list (ADR 0033).
  const choose = selectionKeyLabels(PLATFORM, t);
  const palette = paletteShortcutLabels(PLATFORM, t);
  return [
    fixed(m.quickKeys, t("notes.new")),
    ...anywhere,
    // The command search (ADR 0059): with text selected Ctrl+K links it, see below.
    fixed(`${palette.short}, ${palette.always}`, t("palette.open")),
    // Only while dictation is on: the key does nothing otherwise (ADR 0049).
    ...(dictation === null ? [] : [fixed(dictationKeyName(dictation, t), t("dictation.button"))]),
    fixed("F2", t("notes.rename")),
    fixed(t("key.delete"), t("notes.delete")),
    fixed(
      `${levelShortcutLabel(1, PLATFORM, t)} … ${levelShortcutLabel(3, PLATFORM, t)}`,
      `${t("level.private")}, ${t("level.project")}, ${t("level.team")}`,
    ),
    fixed(sidebarShortcutLabel(PLATFORM, t), t("nav.toggle")),
    // The focus mode, and folding the section at the cursor (ADR 0063).
    fixed(focusShortcutLabel(PLATFORM, t), t("focus.mode")),
    // The notes side by side (ADR 0071).
    fixed(t("links.keys", besideLabels(PLATFORM, t)), t("panes.beside")),
    fixed(
      `${paneShortcutLabel("next", PLATFORM, t)}, ${paneShortcutLabel("previous", PLATFORM, t)}`,
      t("panes.next"),
    ),
    fixed(paneShortcutLabel("large", PLATFORM, t), t("panes.largeKey")),
    fixed(foldShortcutLabel(PLATFORM, t), t("section.toggle")),
    fixed(printShortcutLabel(PLATFORM, t), t("keys.print")),
    // In the open note; F3 goes on in it.
    fixed(findShortcutLabel("find", PLATFORM, t), t("find.menu")),
    fixed(findShortcutLabel("replace", PLATFORM, t), t("find.replaceMenu")),
    fixed(findShortcutLabel("next", PLATFORM, t), t("find.next")),
    fixed(findShortcutLabel("previous", PLATFORM, t), t("find.previous")),
    fixed(textSizeShortcutLabel(PLATFORM, t), t("settings.textSize")),
    fixed(shortcutLabel("bold", PLATFORM, t), t("format.bold")),
    fixed(shortcutLabel("italic", PLATFORM, t), t("format.italic")),
    fixed(shortcutLabel("strike", PLATFORM, t), t("format.strike")),
    fixed(shortcutLabel("heading", PLATFORM, t), t("format.heading")),
    fixed(shortcutLabel("bullet", PLATFORM, t), t("format.bullet")),
    fixed(shortcutLabel("task", PLATFORM, t), t("format.task")),
    // The hint for a date being typed (ADR 0067).
    fixed(t("key.tab"), t("keys.dateHint")),
    fixed(t("key.escape"), t("keys.dateHintHide")),
    // The preview of a link with the cursor in it (ADR 0069).
    fixed(previewLinkShortcutLabel(PLATFORM, t), t("keys.previewLink")),
    // Words that name another note (ADR 0076): the same keys as on a link.
    fixed(PLATFORM === "mac" ? "⌥↩" : `${t("key.alt")}+${t("key.enter")}`, t("keys.linkWords")),
    // A link `[[Title]]` to another note (ADR 0016).
    fixed(shortcutLabel("link", PLATFORM, t), t("palette.linkKey")),
    // The "/" menu and the bar of a table's rows and columns (ADR 0060).
    fixed("/", t("slash.keys")),
    // Text snippets (ADR 0072): `;`, then Tab or Enter.
    fixed(";", t("keys.snippet")),
    fixed(tableBarShortcutLabel(PLATFORM, t), t("table.bar")),
    fixed(chatShortcutLabel(PLATFORM, t), t("chat.title")),
    fixed(t("links.keys", follow), t("keys.followLink")),
    fixed(
      t("links.keys", { click: choose.toggleClick, key: choose.toggleKey }),
      t("keys.selectToggle"),
    ),
    fixed(
      t("links.keys", { click: choose.rangeClick, key: choose.rangeKey }),
      t("keys.selectRange"),
    ),
    fixed(choose.all, t("keys.selectAll")),
    fixed(choose.clear, t("keys.selectClear")),
    // The free board of the paper look (ADR 0039).
    fixed(moveShortcutLabel(PLATFORM, t), t("keys.moveCard")),
    // The calendar (ADR 0062): a task is picked up, moved with the arrows and dropped.
    fixed(t("dictation.keySpace"), t("keys.moveTask")),
    // The task board of a note (ADR 0077).
    fixed(t("dictation.keySpace"), t("keys.boardCard")),
  ];
}

export function KeysList({ m }: { m: NotesModel }) {
  const { prefs } = useDictationView();
  return (
    <dl className="keys-list">
      {keyList(m, prefs.enabled ? prefs.key : null).map(({ keys, label, state }) => (
        <div key={label}>
          {/* Off, taken, unavailable or unreliable: a state, not a key to press. */}
          <dt>
            {keys === null ? (
              m.t("settings.newNoteShortcutOff")
            ) : state === undefined ? (
              <kbd>{keys}</kbd>
            ) : (
              keys
            )}
          </dt>
          <dd>
            {label}
            {state !== undefined && (
              <>
                <br />
                {state}
              </>
            )}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export function KeysDialog({ m, onClose }: { m: NotesModel; onClose: () => void }) {
  return (
    <HelpDialog t={m.t} title={m.t("menu.keys")} onClose={onClose}>
      <KeysList m={m} />
    </HelpDialog>
  );
}

/** The small modal box of Help's pages. */
export function HelpDialog({
  t,
  title,
  wide = false,
  onClose,
  children,
}: {
  t: Translate;
  title: string;
  wide?: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    // Where the focus was when it opened (the app menu's button, or in a narrow window the button
    // that brings the sidebar back, as the sidebar over the notes closed for it).
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    return () => {
      const back =
        before instanceof HTMLElement && before.isConnected && before !== document.body
          ? before
          : document.querySelector<HTMLElement>(".menu-button, [data-focus-id='nav']");
      back?.focus();
    };
  }, []);

  return (
    <dialog
      ref={dialog}
      className={wide ? "keys-dialog wide" : "keys-dialog"}
      aria-labelledby="keys-title"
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
      <div className="keys-box">
        <header className="keys-head">
          <h2 id="keys-title">{title}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("notes.closeSheet")}
            title={t("notes.closeSheet")}
            onClick={onClose}
          >
            <CloseIcon />
          </button>
        </header>
        {children}
      </div>
    </dialog>
  );
}
