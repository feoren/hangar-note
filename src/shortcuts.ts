// Shortcuts of a note window (ADR 0001), defined only here. Ctrl on Windows and Linux, Cmd on
// macOS. Ctrl+N, Ctrl+B and Ctrl+I are what every text editor uses for a new document, bold and
// italic, so the note claims them on purpose; everything else needs Shift, so no Ctrl+letter the
// editor uses is taken: Ctrl+Shift+X strikethrough (as in Google Docs and Word Online),
// Ctrl+Shift+8 bullet list and Ctrl+Shift+9 checklist (as in Google Docs), Ctrl+Shift+H heading.
// Ctrl+Shift+A opens the chat with an AI (ADR 0050).
// Ctrl+K makes a link, as in every editor; CodeMirror binds it on no platform (its Ctrl+K on macOS
// is the Control key, not Cmd). In the notes area it does so only with text selected, else it opens
// the command search (ADR 0059), as in Slack, GitHub and Linear; Ctrl+Shift+P opens that always.
// Escape closes the bar over a selection first (editorFormatBar.ts),
// then leaves the editor, which hides the formatting bar. A sticky window with tabs (ADR 0043)
// switches them with Ctrl+Tab and Ctrl+Shift+Tab; without tabs the keys stay the editor's.
//
// Letters match by `event.key` when it is a Latin letter, so Ctrl+B is bold on Dvorak too, where
// the B is elsewhere; layouts without Latin letters (Cyrillic, Greek) fall back to the key's
// position (`event.code`). Digits always match by position: with Shift held, `event.key` is the
// symbol above the digit, and that differs per layout.
//
// The notes area (Hangar's notes panel) has two of its own: Ctrl+Shift+N starts a quick note and
// F2 renames the open note, as in Hangar.
//
// The three levels above the notes have Ctrl+1 to Ctrl+3 (Cmd on macOS): 1 "Private", 2
// "Project", 3 "Team". No editor command uses Ctrl+digit; with Shift the digits stay the editor's
// (Ctrl+Shift+8 and 9). Ctrl+Shift+S shows or folds away the sidebar: Ctrl+B, the usual key for
// that, is bold in the editor, and neither CodeMirror's keymaps nor the note use Ctrl+Shift+S.
//
// A row of the notes list has two more: Delete puts the note into the trash, and the context menu
// key or Shift+F10 opens the row's menu, the keyboard's way to what a right click shows. A color
// of the sidebar has the same menu keys, and F2 renames it in place, as F2 renames a note. A
// category of the sidebar (ADR 0011) has the same two; a note is filed in one from its row's menu,
// so filing needs no key of its own.
//
// A selection of notes (ADR 0033) in the list: Ctrl+click (Cmd+click) adds a note or takes it out,
// Shift+click selects the range from the last one, Shift and an arrow key extends it, Ctrl+Space
// (Cmd+Return on macOS) toggles the note under the focus, Ctrl+A selects everything shown and
// Escape clears. These keys are matched here and applied only to a key typed on a row of the
// list, so the text fields (the search, the editor) keep Ctrl+A and Escape; plain Space stays what
// it is on a button.
//
// On the free board of the paper look (ADR 0039) Alt and an arrow key move the card under the focus,
// with a selection all selected cards. A card's title is a button, so no text needs these keys.
//
// A link to another note (`[[Title]]`, ADR 0016) opens with one click on its title (the rule is
// `plainClickOpens` in links.ts: not while the cursor stands in it, not on a selection), and also
// with Ctrl+click (Cmd+click on macOS). Alt+Enter opens the link at the cursor from the keyboard;
// CodeMirror binds Ctrl+Enter itself (a blank line below), and no layout types a character with
// Alt+Enter.
//
// Ctrl+P (Cmd+P) prints the open note (ADR 0037), as in every program that prints: the notes area
// prints the note it shows, a sticky note hands its own to the notes area. No text field and no
// CodeMirror keymap uses Ctrl+P, and the WebView's own print of the whole page stays caught
// (`isBrowserKey`), so the key only ever prints a note.
//
// Ctrl+F searches in the open note and Ctrl+H also replaces, as in every text editor; F3 and
// Shift+F3 go on (`matchFindShortcut`). They count only in a note (findKeys.ts): elsewhere they
// stay what they were, caught and without effect. On macOS Cmd+H hides the app, so replacing is
// Option+Cmd+F there, and Cmd+G goes on as well.
//
// Ctrl+. folds or opens the section the cursor stands in (ADR 0063), as in Obsidian's outliners and
// Workflowy; matched by the character, since the dot has another place on many layouts. The usual
// Ctrl+Shift+[ cannot be typed on a German one. F11 switches the focus mode on and off: no part of
// the app and no text field uses it, and programs know it as "only this". macOS shows the desktop
// with F11, so there it is Shift+Cmd+F.
//
// The notes side by side (ADR 0071): F6 and Shift+F6 go to the next and the previous pane, as in
// Hangar, in Windows and in every browser; Shift+F11 shows the focused note large and back, beside
// F11 for the whole window. macOS keeps F11 for itself, so there it is Option+Cmd+Return, which
// CodeMirror leaves free. On a row of the list Alt+click and Alt+Enter open the note beside:
// Ctrl+click and Shift+click choose notes (ADR 0033).
//
// The app menu binds nothing itself: it names the notes area's keys, and beside them the editor's
// own (Ctrl+Z, Ctrl+Y, Ctrl+A; CodeMirror binds them).
//
// Every Ctrl (Cmd) combination of a note and the notes area is one `Chord` below; the matching and
// the label of tooltips and menus both read it, so a key that is shown is always the key that
// works.
//
// One combination works anywhere in the system: a new sticky note (ADR 0012), Win+Alt+N by
// default, Win+Shift+Alt+N or off in the settings. The backend registers it (`hotkey.rs` of the core
// holds the choices and why none is Ctrl+Alt: that is AltGr, which types "ń" with N on the Polish
// layout); here are only the choices and their names.
//
// Two more work the same way (ADR 0017): the quick search over every program, Win+Alt+F by
// default (F as in find), and a note from the clipboard, Win+Alt+V by default (V as in paste),
// each with Win+Shift+Alt and off. Win+Alt+Space was left out: PowerToys' Command Palette opens
// with it. Inside the quick search, Up and Down choose a row, Enter opens it and Escape closes the
// search; none of them types a character.

import type {
  ClipboardNoteShortcut,
  InboxShortcut,
  NewNoteShortcut,
  QuickSearchShortcut,
  ScreenClipShortcut,
} from "./api";
import type { Direction } from "./cardLayout";
import type { Translate } from "./i18n";

export type Platform = "windows" | "mac" | "linux";

/** A note's actions on a Ctrl (Cmd) combination, in the order they are matched. */
const CHORD_ACTIONS = [
  "newNote",
  "bold",
  "italic",
  "strike",
  "heading",
  "bullet",
  "task",
  "link",
] as const;

type ChordAction = (typeof CHORD_ACTIONS)[number];

export type NoteAction = ChordAction | "leave";

export type KeyInfo = Pick<
  KeyboardEvent,
  "key" | "code" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey"
>;

export function platformOf(userAgent: string): Platform {
  if (/Windows/i.test(userAgent)) return "windows";
  if (/Mac/i.test(userAgent)) return "mac";
  return "linux";
}

export function currentPlatform(): Platform {
  return platformOf(typeof navigator === "undefined" ? "" : navigator.userAgent);
}

/** The Latin letter of a key press in lowercase, or `null` for any other key. */
export function letterOf(event: Pick<KeyboardEvent, "key" | "code">): string | null {
  if (/^[a-z]$/i.test(event.key)) return event.key.toLowerCase();
  return /^Key([A-Z])$/.exec(event.code)?.[1]?.toLowerCase() ?? null;
}

function digitOf(event: Pick<KeyboardEvent, "code">): string | null {
  return /^Digit([0-9])$/.exec(event.code)?.[1] ?? null;
}

/** Ctrl (Cmd on macOS) without the other platform's modifier and without Alt. */
function commandKey(event: KeyInfo, platform: Platform): boolean {
  // AltGr arrives as Ctrl+Alt on Windows: it types characters, never a shortcut.
  if (event.altKey) return false;
  return platform === "mac" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
}

/** Ctrl (Cmd on macOS), Shift or not, and a Latin letter or a digit, written in uppercase. */
interface Chord {
  shift: boolean;
  key: string;
}

/** Whether a key press is the chord: letters by `letterOf`, digits by position. */
function pressed(event: KeyInfo, chord: Chord, platform: Platform): boolean {
  if (!commandKey(event, platform) || event.shiftKey !== chord.shift) return false;
  if (/^[0-9]$/.test(chord.key)) return digitOf(event) === chord.key;
  return letterOf(event) === chord.key.toLowerCase();
}

/** "Strg+Umschalt+X" in the UI language, or "⇧⌘X" on macOS. */
function chordLabel(chord: Chord, platform: Platform, t: Translate): string {
  if (platform === "mac") return `${chord.shift ? "⇧" : ""}⌘${chord.key}`;
  return [t("key.ctrl"), ...(chord.shift ? [t("key.shift")] : []), chord.key].join("+");
}

/** The chords of a note window. */
const NOTE_KEYS: Record<ChordAction, Chord> = {
  newNote: { shift: false, key: "N" },
  bold: { shift: false, key: "B" },
  italic: { shift: false, key: "I" },
  strike: { shift: true, key: "X" },
  heading: { shift: true, key: "H" },
  bullet: { shift: true, key: "8" },
  task: { shift: true, key: "9" },
  link: { shift: false, key: "K" },
};

/** The notes area's quick note: never Ctrl+N alone, which the search field and the editor see. */
const QUICK_NOTE: Chord = { shift: true, key: "N" };

const SIDEBAR: Chord = { shift: true, key: "S" };

const PRINT: Chord = { shift: false, key: "P" };

/** The chat with an AI in the open note (ADR 0050): Shift, so Ctrl+A still selects all. */
const CHAT: Chord = { shift: true, key: "A" };

/** Alt+F10 (Option+F10): from the text to the bar of a table's rows and columns (ADR 0060). */
export function matchTableBarShortcut(event: KeyInfo): boolean {
  const { key, altKey, ctrlKey, metaKey, shiftKey } = event;
  return key === "F10" && altKey && !ctrlKey && !metaKey && !shiftKey;
}

/** "Alt+F10" or "⌥F10", for the shortcuts dialog. */
export function tableBarShortcutLabel(platform: Platform, t: Translate): string {
  return platform === "mac" ? "⌥F10" : `${t("key.alt")}+F10`;
}

/** Ctrl+. (Cmd+.): fold or open the section at the cursor (ADR 0063). */
export function matchFoldShortcut(event: KeyInfo, platform: Platform): boolean {
  // With Shift too: that is how the French layout types the dot.
  return commandKey(event, platform) && event.key === ".";
}

/** "Strg+." or "⌘.". */
export function foldShortcutLabel(platform: Platform, t: Translate): string {
  return chordLabel({ shift: false, key: "." }, platform, t);
}

const FOCUS_MAC: Chord = { shift: true, key: "F" };

/**
 * This key ends a composition (Japanese, Chinese) and means nothing else. WebKit tells the end of
 * the composition first and only then the key, and nothing but the old code says so.
 */
export function endsComposition(event: Pick<KeyboardEvent, "isComposing" | "keyCode">): boolean {
  // eslint-disable-next-line @typescript-eslint/no-deprecated
  return event.isComposing || event.keyCode === 229;
}

/**
 * Whether the key leaves a page (trash, archive, tasks and the like): an Escape nothing else used,
 * and not the one that ends a composition in a field.
 */
export function leavesPage(
  event: Pick<KeyboardEvent, "key" | "defaultPrevented" | "isComposing" | "keyCode">,
): boolean {
  return event.key === "Escape" && !event.defaultPrevented && !endsComposition(event);
}

/** F11 (Shift+Cmd+F on macOS): the focus mode of the open note, on and off (ADR 0063). */
export function matchFocusShortcut(event: KeyInfo, platform: Platform): boolean {
  if (platform === "mac") return pressed(event, FOCUS_MAC, platform);
  const { key, altKey, ctrlKey, metaKey, shiftKey } = event;
  return key === "F11" && !altKey && !ctrlKey && !metaKey && !shiftKey;
}

export function focusShortcutLabel(platform: Platform, t: Translate): string {
  return platform === "mac" ? chordLabel(FOCUS_MAC, platform, t) : "F11";
}

export type PaneKey = "next" | "previous" | "large";

/** What a key does with the notes side by side (ADR 0071), or `null`. */
export function matchPaneShortcut(event: KeyInfo, platform: Platform): PaneKey | null {
  const { key, altKey, ctrlKey, metaKey, shiftKey } = event;
  if (platform === "mac" && key === "Enter" && altKey && metaKey && !ctrlKey && !shiftKey) {
    return "large";
  }
  if (altKey || ctrlKey || metaKey) return null;
  if (key === "F6") return shiftKey ? "previous" : "next";
  return platform !== "mac" && key === "F11" && shiftKey ? "large" : null;
}

export function paneShortcutLabel(key: PaneKey, platform: Platform, t: Translate): string {
  if (key === "large") return platform === "mac" ? "⌥⌘↩" : `${t("key.shift")}+F11`;
  if (key === "next") return "F6";
  return platform === "mac" ? "⇧F6" : `${t("key.shift")}+F6`;
}

/** Alt+click on a note of the list opens it beside the others (ADR 0071). */
export function isBesideClick(
  event: Pick<MouseEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
): boolean {
  return event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;
}

/** Alt+Enter on a note of the list does the same. */
export function matchBesideShortcut(event: KeyInfo): boolean {
  return event.key === "Enter" && isBesideClick(event);
}

/** "Alt+Klick" and "Alt+Eingabe", for the shortcuts dialog and the menu. */
export function besideLabels(platform: Platform, t: Translate): { click: string; key: string } {
  const alt = platform === "mac" ? "⌥" : `${t("key.alt")}+`;
  const click = t("links.click");
  return { click: `${alt}${click}`, key: platform === "mac" ? "⌥↩" : `${alt}${t("key.enter")}` };
}

/** Ctrl+Shift+A (Shift+Cmd+A on macOS): open or close the chat of the note. */
export function matchChatShortcut(event: KeyInfo, platform: Platform): boolean {
  return pressed(event, CHAT, platform);
}

export function chatShortcutLabel(platform: Platform, t: Translate): string {
  return chordLabel(CHAT, platform, t);
}

/**
 * The command search (ADR 0059): Ctrl+K, which is also the link of selected text, and Ctrl+Shift+P
 * (as in VS Code), which nothing else uses.
 */
const PALETTE_OR_LINK: Chord = { shift: false, key: "K" };
const PALETTE: Chord = { shift: true, key: "P" };

/**
 * The key that opens the command search, or `null`: "always", or "unlessLink" where a text that
 * can become a link has it first.
 */
export function matchPaletteShortcut(
  event: KeyInfo,
  platform: Platform,
): "always" | "unlessLink" | null {
  if (pressed(event, PALETTE, platform)) return "always";
  return pressed(event, PALETTE_OR_LINK, platform) ? "unlessLink" : null;
}

/** "Strg+K" and "Strg+Umschalt+P", or "⌘K" and "⇧⌘P". */
export function paletteShortcutLabels(
  platform: Platform,
  t: Translate,
): { short: string; always: string } {
  return {
    short: chordLabel(PALETTE_OR_LINK, platform, t),
    always: chordLabel(PALETTE, platform, t),
  };
}

export type PaletteKey = "up" | "down" | "first" | "last" | "run" | "close";

/** The keys inside the command search; every other one is for its field. */
export function matchPaletteKey(event: KeyInfo): PaletteKey | null {
  if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return null;
  switch (event.key) {
    case "ArrowUp":
      return "up";
    case "ArrowDown":
      return "down";
    case "Home":
      return "first";
    case "End":
      return "last";
    case "Enter":
      return "run";
    case "Escape":
      return "close";
    default:
      return null;
  }
}

/** What the search in a note (editorFind.ts) does on a key. */
export type FindAction = "find" | "replace" | "next" | "previous";

const FIND: Chord = { shift: false, key: "F" };
const REPLACE: Chord = { shift: false, key: "H" };

/** The key of the search in a note, or `null`. */
export function matchFindShortcut(event: KeyInfo, platform: Platform): FindAction | null {
  const { key, shiftKey, altKey, ctrlKey, metaKey } = event;
  if (key === "F3" && !altKey && !ctrlKey && !metaKey) return shiftKey ? "previous" : "next";
  if (pressed(event, FIND, platform)) return "find";
  if (platform !== "mac") return pressed(event, REPLACE, platform) ? "replace" : null;
  // By position first: Option+F types another character.
  if (altKey && metaKey && !ctrlKey && !shiftKey && event.code === "KeyF") return "replace";
  return pressed(event, { shift: shiftKey, key: "G" }, platform)
    ? shiftKey
      ? "previous"
      : "next"
    : null;
}

/** "Strg+F", "Umschalt+F3" or "⌥⌘F", for tooltips, menus and the shortcuts dialog. */
export function findShortcutLabel(action: FindAction, platform: Platform, t: Translate): string {
  if (action === "next") return "F3";
  if (action === "previous") return platform === "mac" ? "⇧F3" : `${t("key.shift")}+F3`;
  if (action === "replace" && platform === "mac") return "⌥⌘F";
  return chordLabel(action === "find" ? FIND : REPLACE, platform, t);
}

/**
 * The keys inside the search bar of a note: Enter goes on (or replaces, in its field), with Shift
 * back; Escape closes; Ctrl+Z (Cmd+Z) on one of its buttons takes back a replacement.
 */
export function matchFindBarKey(
  event: KeyInfo,
  platform: Platform,
): "enter" | "shiftEnter" | "close" | "undo" | null {
  const { key, shiftKey, altKey, ctrlKey, metaKey } = event;
  if (!altKey && !ctrlKey && !metaKey) {
    if (key === "Enter") return shiftKey ? "shiftEnter" : "enter";
    if (key === "Escape" && !shiftKey) return "close";
  }
  return pressed(event, { shift: false, key: "Z" }, platform) ? "undo" : null;
}

export type TextSizeKey = "larger" | "smaller" | "reset";

/**
 * Ctrl (Cmd) with plus, minus or 0: the size of the notes' text (ADR 0042), matched by the
 * character so every layout's plus and minus keys work, and by the number pad.
 */
export function matchTextSizeShortcut(event: KeyInfo, platform: Platform): TextSizeKey | null {
  if (!commandKey(event, platform)) return null;
  const { key, code, shiftKey } = event;
  // "+" is a key of its own on German and many other layouts and Shift+"=" on US ones, where
  // people press it without Shift too. Shift+0 types "=" on the German layout: that is no plus.
  if (key === "+" || code === "NumpadAdd" || (key === "=" && code !== "Digit0")) return "larger";
  if (key === "-" || code === "NumpadSubtract" || (key === "_" && code === "Minus")) {
    return "smaller";
  }
  // By position too: the 0 of the French layout types "à" without Shift. The number pad's 0 only
  // while it types a digit: with Num Lock off it is Insert, and Ctrl+Insert copies.
  if (!shiftKey && (code === "Digit0" || key === "0")) return "reset";
  return null;
}

/** "Strg+Plus, Strg+Minus, Strg+0, Strg+Mausrad" in the UI language. */
export function textSizeShortcutLabel(platform: Platform, t: Translate): string {
  return [t("key.plus"), t("key.minus"), "0", t("key.wheel")]
    .map((key) => chordLabel({ shift: false, key }, platform, t))
    .join(", ");
}

/** The chord of a level, 1 to 3. */
function levelChord(position: number): Chord {
  return { shift: false, key: String(position) };
}

/** The action for a key press in a note, or `null` when the key belongs to the editor. */
export function matchNoteShortcut(event: KeyInfo, platform: Platform): NoteAction | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (event.key === "Escape" && plain) return "leave";
  return CHORD_ACTIONS.find((action) => pressed(event, NOTE_KEYS[action], platform)) ?? null;
}

/**
 * Ctrl+Tab and Ctrl+Shift+Tab switch the tabs of a sticky window (ADR 0043), on macOS too, as in
 * browsers: the step to the next (1) or the former (-1) tab, `null` for any other key.
 */
export function matchTabShortcut(event: KeyInfo): 1 | -1 | null {
  if (event.key !== "Tab" || !event.ctrlKey || event.altKey || event.metaKey) return null;
  return event.shiftKey ? -1 : 1;
}

/**
 * Ctrl+Shift+PageUp and PageDown move the focused tab of a sticky window (ADR 0043), as in
 * browsers: one place back (-1) or on (1), `null` for any other key.
 */
export function matchMoveTabShortcut(event: KeyInfo): 1 | -1 | null {
  if (!event.ctrlKey || !event.shiftKey || event.altKey || event.metaKey) return null;
  if (event.key === "PageUp") return -1;
  return event.key === "PageDown" ? 1 : null;
}

export type HubAction = "quickNote" | "rename";

/** The action for a key press in the notes area, or `null`. */
export function matchHubShortcut(event: KeyInfo, platform: Platform): HubAction | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (event.key === "F2" && plain) return "rename";
  return pressed(event, QUICK_NOTE, platform) ? "quickNote" : null;
}

/** Ctrl+click (Cmd+click on macOS) opens a link to another note (ADR 0016). */
export function isFollowClick(
  event: Pick<MouseEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "button">,
  platform: Platform,
): boolean {
  if (event.button !== 0 || event.altKey || event.shiftKey) return false;
  return platform === "mac" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
}

/** Alt+Enter opens the link at the cursor (ADR 0016). */
export function matchFollowLinkShortcut(event: KeyInfo): boolean {
  return (
    event.key === "Enter" && event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey
  );
}

/** Alt+Shift+Enter shows the preview of the link at the cursor or with the focus (ADR 0069). */
export function matchPreviewLinkShortcut(event: KeyInfo): boolean {
  return (
    event.key === "Enter" && event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey
  );
}

/** "Alt+Umschalt+Eingabe" or "⌥⇧↩", for the keys dialog. */
export function previewLinkShortcutLabel(platform: Platform, t: Translate): string {
  return platform === "mac" ? "⌥⇧↩" : `${t("key.alt")}+${t("key.shift")}+${t("key.enter")}`;
}

/** "Klick" and "Alt+Eingabe" or "⌥↩", for the keys dialog. */
export function followLinkLabels(platform: Platform, t: Translate): { click: string; key: string } {
  const key = platform === "mac" ? "⌥↩" : `${t("key.alt")}+${t("key.enter")}`;
  return { click: t("links.click"), key };
}

/** How many levels Ctrl+digit chooses ("Private", "Project", "Team"). */
export const LEVEL_KEYS = 3;

/** The level (1 to 3, in the order the tabs show them) a key press chooses, or `null`. */
export function matchLevelShortcut(event: KeyInfo, platform: Platform): number | null {
  for (let position = 1; position <= LEVEL_KEYS; position++) {
    if (pressed(event, levelChord(position), platform)) return position;
  }
  return null;
}

/** "Strg+3" or "⌘3", for the level tabs' tooltips. */
export function levelShortcutLabel(position: number, platform: Platform, t: Translate): string {
  return chordLabel(levelChord(position), platform, t);
}

/** Ctrl+Shift+S (Shift+Cmd+S on macOS): show or fold away the sidebar. */
export function matchSidebarShortcut(event: KeyInfo, platform: Platform): boolean {
  return pressed(event, SIDEBAR, platform);
}

/** "Strg+Umschalt+S" or "⇧⌘S", for the sidebar button's tooltip. */
export function sidebarShortcutLabel(platform: Platform, t: Translate): string {
  return chordLabel(SIDEBAR, platform, t);
}

/** Ctrl+P (Cmd+P on macOS): print the note (ADR 0037). */
export function matchPrintShortcut(event: KeyInfo, platform: Platform): boolean {
  return pressed(event, PRINT, platform);
}

/** "Strg+P" or "⌘P", for the menus and the shortcuts dialog. */
export function printShortcutLabel(platform: Platform, t: Translate): string {
  return chordLabel(PRINT, platform, t);
}

/**
 * Where the arrow keys, Home and End move the focus among the level tabs: the index of the tab to
 * focus among `count`, or `null` for any other key. Left goes back, Right goes on, the ends wrap.
 * The tabs lie in a row, so Up and Down are left alone (Down opens the project tab's menu).
 */
export function tabTarget(
  event: Pick<KeyInfo, "key" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey">,
  index: number,
  count: number,
): number | null {
  if (count === 0 || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return null;
  switch (event.key) {
    case "ArrowRight":
      return (index + 1) % count;
    case "ArrowLeft":
      return (index - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/**
 * Where the arrow keys, Home and End move the focus inside the sidebar: the index of the entry to
 * focus among `count` entries, or `null` for any other key. Up and Left go back, Down and Right go
 * on; the ends wrap, as in a menu. The list runs top to bottom and ends in a row of icon buttons
 * left to right, so both pairs move the way they point there too. None of the UI languages is
 * written right to left, so the row never flips.
 */
export function sidebarTarget(
  event: Pick<KeyInfo, "key" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey">,
  index: number,
  count: number,
): number | null {
  if (count === 0 || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return null;
  switch (event.key) {
    case "ArrowDown":
    case "ArrowRight":
      return index < 0 ? 0 : (index + 1) % count;
    case "ArrowUp":
    case "ArrowLeft":
      return index < 0 ? count - 1 : (index - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

/**
 * Where the arrow keys, Home and End move the choice in a small radio group (the look switch): the
 * index of the radio to focus and choose among `count`, or `null` for any other key. Left and Up go
 * back, Right and Down go on, the ends wrap, as a radio group does. In a right-to-left page Left
 * and Right swap, as the row does.
 */
export function radioTarget(
  event: Pick<KeyInfo, "key" | "ctrlKey" | "shiftKey" | "altKey" | "metaKey">,
  index: number,
  count: number,
  rtl = false,
): number | null {
  if (count === 0 || event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return null;
  const forward = rtl ? "ArrowLeft" : "ArrowRight";
  const backward = rtl ? "ArrowRight" : "ArrowLeft";
  switch (event.key) {
    case forward:
    case "ArrowDown":
      return (index + 1) % count;
    case backward:
    case "ArrowUp":
      return (index - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}

export type RowAction = "delete" | "menu";

/** The action for a key press on a row of the notes list, or `null`. */
export function matchRowShortcut(event: KeyInfo): RowAction | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (event.key === "Delete" && plain) return "delete";
  if (event.key === "ContextMenu" && plain) return "menu";
  const onlyShift = event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey;
  if (event.key === "F10" && onlyShift) return "menu";
  return null;
}

export type ColorRowAction = "rename" | "menu";

/** The action for a key press on a color of the sidebar, or `null`. */
export function matchColorRowShortcut(event: KeyInfo): ColorRowAction | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (event.key === "F2" && plain) return "rename";
  return matchRowShortcut(event) === "menu" ? "menu" : null;
}

/** The action for a key press on a category of the sidebar: the keys of a color row. */
export function matchCategoryShortcut(event: KeyInfo): ColorRowAction | null {
  return matchColorRowShortcut(event);
}

const ARROWS: Readonly<Partial<Record<string, Direction>>> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
};

/** Alt and an arrow key on a card: the direction it moves in (ADR 0039), or `null`. */
export function matchMoveShortcut(event: KeyInfo): Direction | null {
  if (!event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return null;
  return ARROWS[event.key] ?? null;
}

/** "Alt+Pfeiltaste" or "⌥Pfeiltaste", for the shortcuts dialog. */
export function moveShortcutLabel(platform: Platform, t: Translate): string {
  return `${platform === "mac" ? "⌥" : `${t("key.alt")}+`}${t("key.arrow")}`;
}

/** An arrow key without any other: the direction the focus moves in, or `null`. */
export function arrowDirection(event: KeyInfo): Direction | null {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return null;
  return ARROWS[event.key] ?? null;
}

export type CalendarKey =
  | { kind: "days"; days: number }
  | { kind: "month"; step: 1 | -1 }
  | { kind: "weekStart" }
  | { kind: "weekEnd" };

const DAY_STEPS: Readonly<Partial<Record<string, number>>> = {
  ArrowLeft: -1,
  ArrowRight: 1,
  ArrowUp: -7,
  ArrowDown: 7,
};

/** A key on a day of the calendar (ADR 0062): the day or month the choice moves to, or `null`. */
export function matchCalendarKey(event: KeyInfo): CalendarKey | null {
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return null;
  const days = DAY_STEPS[event.key];
  if (days !== undefined) return { kind: "days", days };
  if (event.key === "PageUp") return { kind: "month", step: -1 };
  if (event.key === "PageDown") return { kind: "month", step: 1 };
  if (event.key === "Home") return { kind: "weekStart" };
  return event.key === "End" ? { kind: "weekEnd" } : null;
}

/** Space on a task of the calendar picks it up to move it. */
export function matchPickUpKey(event: KeyInfo): boolean {
  return event.key === " " && !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
}

export type CarryKey =
  { kind: "days"; days: number } | { kind: "drop" } | { kind: "cancel" } | { kind: "leave" };

/**
 * A key while a task is held on the calendar: move it, drop it (Enter, Space), cancel (Escape) or
 * leave it behind (Tab, which still moves the focus); `null` for any other.
 */
export function matchCarryKey(event: KeyInfo): CarryKey | null {
  if (event.key === "Escape") return { kind: "cancel" };
  if (event.key === "Tab") return { kind: "leave" };
  if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return null;
  if (event.key === "Enter" || event.key === " ") return { kind: "drop" };
  const days = DAY_STEPS[event.key];
  return days === undefined ? null : { kind: "days", days };
}

export type SelectionKey =
  "extendUp" | "extendDown" | "extendLeft" | "extendRight" | "toggle" | "all" | "clear";

/**
 * The selection's action for a key press on a row of the notes list, or `null` (ADR 0033). The
 * caller applies it only to a key typed on a row, never in a text field.
 */
export function matchSelectionShortcut(event: KeyInfo, platform: Platform): SelectionKey | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (event.key === "Escape" && plain) return "clear";
  const onlyShift = event.shiftKey && !event.ctrlKey && !event.metaKey && !event.altKey;
  if (onlyShift) {
    switch (event.key) {
      case "ArrowUp":
        return "extendUp";
      case "ArrowDown":
        return "extendDown";
      case "ArrowLeft":
        return "extendLeft";
      case "ArrowRight":
        return "extendRight";
      default:
        return null;
    }
  }
  if (!commandKey(event, platform) || event.shiftKey) return null;
  // On macOS Cmd+Space is Spotlight and Ctrl+Space switches the input source, so the Mac takes
  // Cmd+Return, which the system leaves free and which keeps Cmd as the key that toggles, as Cmd+click.
  if (platform === "mac")
    return event.key === "Enter" ? "toggle" : letterOf(event) === "a" ? "all" : null;
  if (event.key === " " || event.code === "Space") return "toggle";
  return letterOf(event) === "a" ? "all" : null;
}

export type SelectionClick = "toggle" | "range" | "rangeAdd";

/**
 * What a click on a row does to the selection (ADR 0033): Ctrl+click (Cmd+click on macOS) toggles
 * the note, Shift+click selects the range, both together add the range; a plain click is none of
 * them and opens the note.
 */
export function selectionClick(
  event: Pick<MouseEvent, "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "button">,
  platform: Platform,
): SelectionClick | null {
  // AltGr is Ctrl+Alt on Windows: never a selection.
  if (event.button !== 0 || event.altKey) return null;
  const command =
    platform === "mac" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  const other = platform === "mac" ? event.ctrlKey : event.metaKey;
  if (other) return null;
  if (command) return event.shiftKey ? "rangeAdd" : "toggle";
  return event.shiftKey ? "range" : null;
}

/** The selection's keys as the shortcuts dialog names them ("Strg+Klick", "Umschalt+Pfeiltaste"). */
export function selectionKeyLabels(
  platform: Platform,
  t: Translate,
): {
  toggleClick: string;
  toggleKey: string;
  rangeClick: string;
  rangeKey: string;
  all: string;
  clear: string;
} {
  const mac = platform === "mac";
  const command = mac ? "⌘" : `${t("key.ctrl")}+`;
  const shift = mac ? "⇧" : `${t("key.shift")}+`;
  return {
    toggleClick: `${command}${t("links.click")}`,
    toggleKey: mac ? "⌘↩" : `${command}${t("key.space")}`,
    rangeClick: `${shift}${t("links.click")}`,
    rangeKey: `${shift}${t("key.arrow")}`,
    all: editShortcutLabel("selectAll", platform, t),
    clear: t("key.escape"),
  };
}

/** The editor's undo, redo and select all, as the app menu names them. */
export function editShortcutLabel(
  command: "undo" | "redo" | "selectAll",
  platform: Platform,
  t: Translate,
): string {
  if (platform === "mac") return { undo: "⌘Z", redo: "⇧⌘Z", selectAll: "⌘A" }[command];
  return `${t("key.ctrl")}+${{ undo: "Z", redo: "Y", selectAll: "A" }[command]}`;
}

/** "Strg+Umschalt+N" or "⇧⌘N", for tooltips and hints. */
export function hubShortcutLabel(action: HubAction, platform: Platform, t: Translate): string {
  if (action === "rename") return "F2";
  return chordLabel(QUICK_NOTE, platform, t);
}

/**
 * Keys with which the WebView would reload, print or search the page (F5, Ctrl+R, Ctrl+P, Ctrl+F
 * and F3, also with Shift or Ctrl). A reload throws away what a note has not saved yet; the
 * WebView's print would put the whole window on paper, and the browser's find bar does not belong
 * in the app: a note has a search of its own (`matchFindShortcut`). Ctrl+P stays caught here and
 * prints the note instead (`matchPrintShortcut`, ADR 0037).
 */
export function isBrowserKey(event: KeyInfo, platform: Platform): boolean {
  if (event.key === "F5" || event.key === "F3") return !event.altKey && !event.metaKey;
  if (!commandKey(event, platform)) return false;
  const letter = letterOf(event);
  return letter === "r" || letter === "p" || letter === "f";
}

/** "Strg+Umschalt+X" or "⇧⌘X", for tooltips. */
export function shortcutLabel(action: ChordAction, platform: Platform, t: Translate): string {
  return chordLabel(NOTE_KEYS[action], platform, t);
}

/** The choices for a new note anywhere in the system, in the order the settings offer them. */
export const NEW_NOTE_SHORTCUTS: readonly NewNoteShortcut[] = [
  "win-alt-n",
  "win-shift-alt-n",
  "off",
];

/** "Win+Alt+F", "⌥⌘F" or "Super+Alt+F" for the Windows key, Alt, Shift or not, and `key`. */
function globalLabel(key: string, shift: boolean, platform: Platform, t: Translate): string {
  if (platform === "mac") return `⌥${shift ? "⇧" : ""}⌘${key}`;
  const win = platform === "windows" ? t("key.win") : "Super";
  return [win, ...(shift ? [t("key.shift")] : []), t("key.alt"), key].join("+");
}

/**
 * "Win+Alt+N", "⌥⌘N" on macOS (the Windows key is Cmd there) or "Super+Alt+N" on Linux; `null`
 * for off.
 */
export function newNoteShortcutLabel(
  choice: NewNoteShortcut,
  platform: Platform,
  t: Translate,
): string | null {
  if (choice === "off") return null;
  return globalLabel("N", choice === "win-shift-alt-n", platform, t);
}

/** The choices of the quick search (ADR 0017), in the order the settings offer them. */
export const QUICK_SEARCH_SHORTCUTS: readonly QuickSearchShortcut[] = [
  "win-alt-f",
  "win-shift-alt-f",
  "off",
];

/** The choices of a note from the clipboard (ADR 0017), in the order the settings offer them. */
export const CLIPBOARD_NOTE_SHORTCUTS: readonly ClipboardNoteShortcut[] = [
  "win-alt-v",
  "win-shift-alt-v",
  "off",
];

/** The choices of the inbox note's combination (ADR 0068), in the order the settings offer them. */
export const INBOX_SHORTCUTS: readonly InboxShortcut[] = ["win-alt-i", "win-shift-alt-i", "off"];

/** "Win+Alt+F" and its forms, `null` for off. */
export function quickSearchShortcutLabel(
  choice: QuickSearchShortcut,
  platform: Platform,
  t: Translate,
): string | null {
  if (choice === "off") return null;
  return globalLabel("F", choice === "win-shift-alt-f", platform, t);
}

/** "Win+Alt+V" and its forms, `null` for off. */
export function clipboardNoteShortcutLabel(
  choice: ClipboardNoteShortcut,
  platform: Platform,
  t: Translate,
): string | null {
  if (choice === "off") return null;
  return globalLabel("V", choice === "win-shift-alt-v", platform, t);
}

/** The key of a note from a part of the screen (ADR 0066), Windows only. */
export const SCREEN_CLIP_SHORTCUTS: readonly ScreenClipShortcut[] = [
  "win-alt-s",
  "win-shift-alt-s",
  "off",
];

export function screenClipShortcutLabel(
  choice: ScreenClipShortcut,
  platform: Platform,
  t: Translate,
): string | null {
  if (choice === "off") return null;
  return globalLabel("S", choice === "win-shift-alt-s", platform, t);
}

/** "Win+Alt+I" and its forms, `null` for off. */
export function inboxShortcutLabel(
  choice: InboxShortcut,
  platform: Platform,
  t: Translate,
): string | null {
  if (choice === "off") return null;
  return globalLabel("I", choice === "win-shift-alt-i", platform, t);
}

export type SearchKey = "up" | "down" | "open" | "close";

export type SuggestKey = "up" | "down" | "accept" | "close";

/**
 * The keys of the filter suggestions under a search field (ADR 0025): Up and Down choose, Enter
 * or Tab take the chosen word, Escape closes the list. Plain keys only, so Shift+Tab and every
 * chord keep their meaning.
 */
export function matchSuggestKey(event: KeyInfo): SuggestKey | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (!plain) return null;
  switch (event.key) {
    case "ArrowUp":
      return "up";
    case "ArrowDown":
      return "down";
    case "Enter":
    case "Tab":
      return "accept";
    case "Escape":
      return "close";
    default:
      return null;
  }
}

/** The quick search's keys (ADR 0017): Up and Down choose, Enter opens, Escape closes. */
export function matchSearchKey(event: KeyInfo): SearchKey | null {
  const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  if (!plain) return null;
  switch (event.key) {
    case "ArrowUp":
      return "up";
    case "ArrowDown":
      return "down";
    case "Enter":
      return "open";
    case "Escape":
      return "close";
    default:
      return null;
  }
}

// ---- Dictation (ADR 0049), as in Hangar ---------------------------------------------------------
//
// A key held, not pressed: right Ctrl (default), F8, F9, F10 or Ctrl+Shift+Space. None of them is
// bound elsewhere in a note (Shift+F10 is a row's menu; F10 alone is free).

/** The key held for dictation, chosen in Settings > Dictation. */
export type DictationKey = "controlRight" | "f8" | "f9" | "f10" | "ctrlShiftSpace";

/** In the order the settings list them. */
export const DICTATION_KEYS: readonly DictationKey[] = [
  "controlRight",
  "f8",
  "f9",
  "f10",
  "ctrlShiftSpace",
];

/**
 * Right Ctrl records only after it was held this long with no other key: a tap, or Ctrl+C typed
 * with the right Ctrl, never opens the microphone.
 */
export const CONTROL_HOLD_DELAY_MS = 300;

const FUNCTION_KEYS: Partial<Record<DictationKey, string>> = { f8: "F8", f9: "F9", f10: "F10" };

function noModifier(event: KeyInfo): boolean {
  return !event.ctrlKey && !event.shiftKey && !event.altKey && !event.metaKey;
}

/**
 * Dictation chord: Ctrl+Shift+Space. Space keeps both modifiers free of letters; neither
 * CodeMirror nor the app binds Ctrl+Shift+Space (without Shift, Ctrl+Space toggles a note of the
 * list's selection).
 */
export function isDictationChord(event: KeyInfo): boolean {
  return (
    event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && event.code === "Space"
  );
}

/**
 * The key press that starts a hold of `key`. Right Ctrl goes by its position (`code`): AltGr on
 * Windows arrives as a left Ctrl plus right Alt, so it never matches, and Shift, Alt or Meta held
 * along make it some other shortcut. F8 to F10 count only without a modifier.
 */
export function startsDictation(key: DictationKey, event: KeyInfo): boolean {
  if (key === "ctrlShiftSpace") return isDictationChord(event);
  if (key === "controlRight") {
    return event.code === "ControlRight" && !event.shiftKey && !event.altKey && !event.metaKey;
  }
  return event.code === FUNCTION_KEYS[key] && noModifier(event);
}

/**
 * Releasing the key ends the hold; for the chord, releasing any of its keys, so a lost keyup of
 * one never keeps it on.
 */
export function endsDictation(
  key: DictationKey,
  event: Pick<KeyboardEvent, "key" | "code">,
): boolean {
  if (key === "ctrlShiftSpace") {
    return event.code === "Space" || event.key === "Control" || event.key === "Shift";
  }
  if (key === "controlRight") return event.code === "ControlRight";
  return event.code === FUNCTION_KEYS[key];
}

type HoldKey = KeyInfo & Pick<KeyboardEvent, "repeat">;

export interface HoldHandlers {
  /** The hold began: open the microphone. */
  onStart: () => void;
  /** The key went up, or the window lost the focus: close it and write the text. */
  onEnd: () => void;
  /** Right Ctrl became part of a shortcut after `onStart`: close it and drop the text. */
  onDiscard: () => void;
}

/**
 * - `waiting`: right Ctrl is down, not yet for `CONTROL_HOLD_DELAY_MS`.
 * - `held`: `onStart` ran.
 * - `spoiled`: right Ctrl is still down, but another key or the mouse made it a shortcut. Nothing
 *   starts until it goes up.
 */
type HoldPhase =
  | { kind: "idle" }
  | { kind: "waiting"; timer: ReturnType<typeof setTimeout> }
  | { kind: "held" }
  | { kind: "spoiled" };

/**
 * Hold semantics for the dictation key: `onStart` once per hold (key repeats ignored), `onEnd`
 * once on its release or on `release` (window blur). Right Ctrl is a modifier, so it starts only
 * after `CONTROL_HOLD_DELAY_MS` without another key, and another key or a click while it is down
 * hands it back to that shortcut: before the start nothing happens, after it `onDiscard`. The
 * methods return whether the event belongs to the hold, so the caller can stop its default; right
 * Ctrl's own events never do.
 */
export class KeyHold {
  private phase: HoldPhase = { kind: "idle" };

  constructor(
    private readonly key: DictationKey,
    private readonly handlers: HoldHandlers,
  ) {}

  get active(): boolean {
    return this.phase.kind === "held";
  }

  /** Right Ctrl shares its key with shortcuts; the other keys belong to dictation alone. */
  private get modifier(): boolean {
    return this.key === "controlRight";
  }

  private own(event: HoldKey): boolean {
    return this.modifier ? event.code === "ControlRight" : startsDictation(this.key, event);
  }

  keydown(event: HoldKey): boolean {
    if (this.phase.kind === "spoiled" && this.own(event) && !event.repeat) {
      // A fresh press: the release of the spoiled one got lost.
      this.phase = { kind: "idle" };
    }
    if (this.phase.kind === "idle") {
      if (!startsDictation(this.key, event)) return false;
      if (!event.repeat) this.begin();
      return !this.modifier;
    }
    if (this.own(event)) return !this.modifier;
    if (this.modifier) this.interrupt();
    return false;
  }

  keyup(event: Pick<KeyboardEvent, "key" | "code">): boolean {
    if (this.phase.kind === "idle" || !endsDictation(this.key, event)) return false;
    this.finish();
    return !this.modifier;
  }

  /** A mouse button or the wheel: with right Ctrl down, that is Ctrl+click or Ctrl+wheel. */
  pointer(): void {
    if (this.modifier) this.interrupt();
  }

  /** The window lost the focus: its keyup would never arrive. */
  release(): void {
    this.finish();
  }

  private begin(): void {
    if (!this.modifier) {
      this.phase = { kind: "held" };
      this.handlers.onStart();
      return;
    }
    const timer = setTimeout(() => {
      if (this.phase.kind !== "waiting") return;
      this.phase = { kind: "held" };
      this.handlers.onStart();
    }, CONTROL_HOLD_DELAY_MS);
    this.phase = { kind: "waiting", timer };
  }

  private interrupt(): void {
    const phase = this.phase;
    if (phase.kind === "idle" || phase.kind === "spoiled") return;
    if (phase.kind === "waiting") clearTimeout(phase.timer);
    this.phase = { kind: "spoiled" };
    if (phase.kind === "held") this.handlers.onDiscard();
  }

  private finish(): void {
    const phase = this.phase;
    if (phase.kind === "waiting") clearTimeout(phase.timer);
    this.phase = { kind: "idle" };
    if (phase.kind === "held") this.handlers.onEnd();
  }
}

/**
 * The dictation key's name. `inline` fits the help sentence ("Hold the right Ctrl key and
 * speak."); otherwise the name as the settings list it.
 */
export function dictationKeyName(key: DictationKey, t: Translate, inline = false): string {
  if (key === "controlRight") {
    return t(inline ? "dictation.keyRightCtrlInline" : "dictation.keyRightCtrl");
  }
  if (key === "ctrlShiftSpace")
    return `${t("key.ctrl")}+${t("key.shift")}+${t("dictation.keySpace")}`;
  return FUNCTION_KEYS[key] ?? key;
}

/**
 * Undo and redo outside a text field, where the editor cannot hear them: on the task board
 * (ADR 0077). Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y (Cmd on macOS).
 */
export function matchHistoryKey(event: KeyInfo, platform: Platform): "undo" | "redo" | null {
  if (pressed(event, { shift: false, key: "Z" }, platform)) return "undo";
  if (pressed(event, { shift: true, key: "Z" }, platform)) return "redo";
  if (platform !== "mac" && pressed(event, { shift: false, key: "Y" }, platform)) return "redo";
  return null;
}
