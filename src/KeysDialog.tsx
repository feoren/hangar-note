// "Keyboard shortcuts" from the app menu's Help: the keys that matter, in a small modal dialog
// (the native <dialog>: Escape closes it and the focus stays inside). The focus goes back to where
// it was when it closes. The hangar look shows the same list while there are no notes. Every key
// comes from shortcuts.ts, the module that also binds it.

import { useEffect, useRef } from "react";

import { CloseIcon } from "./icons";
import {
  followLinkLabels,
  levelShortcutLabel,
  newNoteShortcutLabel,
  shortcutLabel,
  sidebarShortcutLabel,
} from "./shortcuts";
import { PLATFORM, type NotesModel } from "./useNotesArea";

/**
 * The keys and what they do. `keys` is `null` for a combination that is off; `state` says why a
 * combination does not work here (another program holds it), so it is not shown as a key to press.
 */
export interface KeyEntry {
  keys: string | null;
  label: string;
  state?: string | undefined;
}

/** The keys and what they do, in the order they matter to someone new. */
export function keyList(m: NotesModel): KeyEntry[] {
  const { t } = m;
  // The new note anywhere (ADR 0012) as the settings have it, left out where the backend has none.
  const anywhere: KeyEntry[] =
    m.newNoteShortcut === undefined
      ? []
      : [
          {
            keys: newNoteShortcutLabel(m.newNoteShortcut, PLATFORM, t),
            label: t("keys.newAnywhere"),
            state:
              m.newNoteShortcut !== "off" && m.newNoteShortcutState === "taken"
                ? t("keys.newAnywhereTaken")
                : undefined,
          },
        ];
  const fixed = (keys: string, label: string): KeyEntry => ({ keys, label });
  const follow = followLinkLabels(PLATFORM, t);
  return [
    fixed(m.quickKeys, t("notes.new")),
    ...anywhere,
    fixed("F2", t("notes.rename")),
    fixed(t("key.delete"), t("notes.delete")),
    fixed(
      `${levelShortcutLabel(1, PLATFORM, t)} … ${levelShortcutLabel(3, PLATFORM, t)}`,
      `${t("level.private")}, ${t("level.project")}, ${t("level.team")}`,
    ),
    fixed(sidebarShortcutLabel(PLATFORM, t), t("nav.toggle")),
    fixed(shortcutLabel("bold", PLATFORM, t), t("format.bold")),
    fixed(shortcutLabel("italic", PLATFORM, t), t("format.italic")),
    fixed(shortcutLabel("strike", PLATFORM, t), t("format.strike")),
    fixed(shortcutLabel("bullet", PLATFORM, t), t("format.bullet")),
    fixed(shortcutLabel("task", PLATFORM, t), t("format.task")),
    // A link `[[Title]]` to another note (ADR 0016).
    fixed(t("links.keys", follow), t("keys.followLink")),
  ];
}

export function KeysList({ m }: { m: NotesModel }) {
  return (
    <dl className="keys-list">
      {keyList(m).map(({ keys, label, state }) => (
        <div key={label}>
          {/* Off, or held by another program: a state, not a key to press. */}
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
  const { t } = m;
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
      className="keys-dialog"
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
          <h2 id="keys-title">{t("menu.keys")}</h2>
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
        <KeysList m={m} />
      </div>
    </dialog>
  );
}
