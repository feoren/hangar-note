import { describe, expect, it } from "vitest";

import { createTranslator } from "./i18n";
import {
  endsComposition,
  findShortcutLabel,
  matchFindBarKey,
  matchFindShortcut,
  matchHistoryKey,
  arrowDirection,
  editShortcutLabel,
  followLinkLabels,
  hubShortcutLabel,
  isBrowserKey,
  isFollowClick,
  letterOf,
  levelShortcutLabel,
  matchHubShortcut,
  matchCategoryShortcut,
  matchColorRowShortcut,
  matchFollowLinkShortcut,
  matchLevelShortcut,
  matchMoveShortcut,
  matchNoteShortcut,
  matchMoveTabShortcut,
  matchTabShortcut,
  moveShortcutLabel,
  matchChatShortcut,
  matchPaletteKey,
  matchPaletteShortcut,
  matchPrintShortcut,
  matchFocusShortcut,
  matchPaneShortcut,
  matchBesideShortcut,
  isBesideClick,
  besideLabels,
  paneShortcutLabel,
  matchFoldShortcut,
  focusShortcutLabel,
  foldShortcutLabel,
  paletteShortcutLabels,
  matchRowShortcut,
  matchSidebarShortcut,
  matchTableBarShortcut,
  NEW_NOTE_SHORTCUTS,
  newNoteShortcutLabel,
  CLIPBOARD_NOTE_SHORTCUTS,
  clipboardNoteShortcutLabel,
  INBOX_SHORTCUTS,
  inboxShortcutLabel,
  matchPreviewLinkShortcut,
  previewLinkShortcutLabel,
  matchSearchKey,
  matchSelectionShortcut,
  selectionClick,
  selectionKeyLabels,
  matchSuggestKey,
  matchTextSizeShortcut,
  textSizeShortcutLabel,
  QUICK_SEARCH_SHORTCUTS,
  quickSearchShortcutLabel,
  platformOf,
  printShortcutLabel,
  radioTarget,
  shortcutLabel,
  sidebarShortcutLabel,
  sidebarTarget,
  tabTarget,
  type KeyInfo,
  type Platform,
  screenClipShortcutLabel,
  SCREEN_CLIP_SHORTCUTS,
} from "./shortcuts";

interface Press {
  key?: string;
  code?: string;
  ctrl?: boolean;
  shift?: boolean;
  alt?: boolean;
  meta?: boolean;
}

function press(p: Press) {
  return {
    key: p.key ?? "",
    code: p.code ?? "",
    ctrlKey: p.ctrl ?? false,
    shiftKey: p.shift ?? false,
    altKey: p.alt ?? false,
    metaKey: p.meta ?? false,
  };
}

describe("matchNoteShortcut", () => {
  const cases: [Platform, Press, ReturnType<typeof matchNoteShortcut>][] = [
    ["windows", { key: "n", code: "KeyN", ctrl: true }, "newNote"],
    ["windows", { key: "b", code: "KeyB", ctrl: true }, "bold"],
    ["windows", { key: "i", code: "KeyI", ctrl: true }, "italic"],
    ["windows", { key: "X", code: "KeyX", ctrl: true, shift: true }, "strike"],
    ["linux", { key: "b", code: "KeyB", ctrl: true }, "bold"],
    ["mac", { key: "b", code: "KeyB", meta: true }, "bold"],
    ["mac", { key: "x", code: "KeyX", meta: true, shift: true }, "strike"],
    // Lists need Shift: Ctrl+8 and Ctrl+9 stay free. With Shift, a German layout types "(" and ")".
    ["windows", { key: "(", code: "Digit8", ctrl: true, shift: true }, "bullet"],
    ["windows", { key: ")", code: "Digit9", ctrl: true, shift: true }, "task"],
    ["mac", { key: "*", code: "Digit8", meta: true, shift: true }, "bullet"],
    ["windows", { key: "H", code: "KeyH", ctrl: true, shift: true }, "heading"],
    ["windows", { key: "k", code: "KeyK", ctrl: true }, "link"],
    ["mac", { key: "k", code: "KeyK", meta: true }, "link"],
    ["windows", { key: "Escape", code: "Escape" }, "leave"],
  ];

  it.each(cases)("%s %j is %s", (platform, keys, action) => {
    expect(matchNoteShortcut(press(keys), platform)).toBe(action);
  });

  it("leaves everything else to the editor", () => {
    const none: [Platform, Press][] = [
      // Plain typing, also of the letters the shortcuts use.
      ["windows", { key: "b", code: "KeyB" }],
      ["windows", { key: "B", code: "KeyB", shift: true }],
      // Ctrl+X alone is cut, Ctrl+Shift+B nothing of ours.
      ["windows", { key: "x", code: "KeyX", ctrl: true }],
      ["windows", { key: "B", code: "KeyB", ctrl: true, shift: true }],
      // AltGr is Ctrl+Alt on Windows: it types characters, never a shortcut.
      ["windows", { key: "b", code: "KeyB", ctrl: true, alt: true }],
      // The other platform's modifier.
      ["mac", { key: "b", code: "KeyB", ctrl: true }],
      ["mac", { key: "k", code: "KeyK", ctrl: true }],
      // Ctrl+Shift+K deletes the line, Ctrl+H stays free.
      ["windows", { key: "K", code: "KeyK", ctrl: true, shift: true }],
      ["windows", { key: "h", code: "KeyH", ctrl: true }],
      ["windows", { key: "b", code: "KeyB", meta: true }],
      // Escape with a modifier, Ctrl+A, Ctrl+Z stay with the editor.
      ["windows", { key: "Escape", code: "Escape", shift: true }],
      ["windows", { key: "a", code: "KeyA", ctrl: true }],
      ["windows", { key: "z", code: "KeyZ", ctrl: true }],
      // Digits without Shift, and AltGr with a digit (types "[" or "]" on a German layout).
      ["windows", { key: "8", code: "Digit8", ctrl: true }],
      ["windows", { key: "[", code: "Digit8", ctrl: true, alt: true }],
      ["windows", { key: "(", code: "Digit8", ctrl: true, alt: true, shift: true }],
    ];
    for (const [platform, keys] of none) {
      expect(matchNoteShortcut(press(keys), platform), JSON.stringify(keys)).toBeNull();
    }
  });

  it("follows the letter the layout types, so Dvorak finds its own B", () => {
    // Dvorak puts B where QWERTY has N, and X where QWERTY has B.
    expect(matchNoteShortcut(press({ key: "b", code: "KeyN", ctrl: true }), "windows")).toBe(
      "bold",
    );
    expect(matchNoteShortcut(press({ key: "n", code: "KeyL", ctrl: true }), "windows")).toBe(
      "newNote",
    );
    expect(
      matchNoteShortcut(press({ key: "X", code: "KeyB", ctrl: true, shift: true }), "windows"),
    ).toBe("strike");
    // German QWERTZ: the Z key where QWERTY has Y is undo, not anything of ours.
    expect(matchNoteShortcut(press({ key: "z", code: "KeyY", ctrl: true }), "windows")).toBeNull();
  });

  it("falls back to the key position on layouts without Latin letters", () => {
    // Russian JCUKEN types "и" on the B key, "ш" on the I key, "ч" on the X key.
    expect(matchNoteShortcut(press({ key: "и", code: "KeyB", ctrl: true }), "windows")).toBe(
      "bold",
    );
    expect(matchNoteShortcut(press({ key: "ш", code: "KeyI", ctrl: true }), "linux")).toBe(
      "italic",
    );
    expect(
      matchNoteShortcut(press({ key: "Ч", code: "KeyX", ctrl: true, shift: true }), "windows"),
    ).toBe("strike");
    // Greek, AltGr held: still never a shortcut.
    expect(
      matchNoteShortcut(press({ key: "β", code: "KeyB", ctrl: true, alt: true }), "windows"),
    ).toBeNull();
  });
});

describe("letterOf", () => {
  it("prefers the typed Latin letter and falls back to the position", () => {
    expect(letterOf({ key: "B", code: "KeyN" })).toBe("b");
    expect(letterOf({ key: "и", code: "KeyB" })).toBe("b");
    expect(letterOf({ key: "ß", code: "Minus" })).toBeNull();
    expect(letterOf({ key: "8", code: "Digit8" })).toBeNull();
  });
});

describe("isBrowserKey", () => {
  it("catches reloading and printing", () => {
    const caught: [Platform, Press][] = [
      ["windows", { key: "F5", code: "F5" }],
      ["windows", { key: "F5", code: "F5", ctrl: true }],
      ["windows", { key: "F5", code: "F5", shift: true }],
      ["windows", { key: "r", code: "KeyR", ctrl: true }],
      ["windows", { key: "R", code: "KeyR", ctrl: true, shift: true }],
      ["windows", { key: "p", code: "KeyP", ctrl: true }],
      ["linux", { key: "P", code: "KeyP", ctrl: true, shift: true }],
      ["mac", { key: "r", code: "KeyR", meta: true }],
      // The find bar.
      ["windows", { key: "f", code: "KeyF", ctrl: true }],
      ["windows", { key: "F", code: "KeyF", ctrl: true, shift: true }],
      ["mac", { key: "f", code: "KeyF", meta: true }],
      ["windows", { key: "F3", code: "F3" }],
      ["windows", { key: "F3", code: "F3", shift: true }],
      // Dvorak types P where QWERTY has R, and the Cyrillic layout "к" on the R key.
      ["windows", { key: "p", code: "KeyR", ctrl: true }],
      ["windows", { key: "к", code: "KeyR", ctrl: true }],
    ];
    for (const [platform, keys] of caught) {
      expect(isBrowserKey(press(keys), platform), JSON.stringify(keys)).toBe(true);
    }
  });

  it("leaves typing, editing and AltGr alone", () => {
    const free: [Platform, Press][] = [
      ["windows", { key: "r", code: "KeyR" }],
      ["windows", { key: "P", code: "KeyP", shift: true }],
      ["windows", { key: "c", code: "KeyC", ctrl: true }],
      ["windows", { key: "v", code: "KeyV", ctrl: true }],
      // Dvorak types L where QWERTY has P: Ctrl+L there is not printing.
      ["windows", { key: "l", code: "KeyP", ctrl: true }],
      ["windows", { key: "r", code: "KeyR", ctrl: true, alt: true }],
      ["windows", { key: "F5", code: "F5", alt: true }],
      ["mac", { key: "r", code: "KeyR", ctrl: true }],
      ["windows", { key: "f", code: "KeyF" }],
      // Dvorak types U where QWERTY has F: Ctrl+U there is not searching.
      ["windows", { key: "u", code: "KeyF", ctrl: true }],
      ["windows", { key: "f", code: "KeyF", ctrl: true, alt: true }],
    ];
    for (const [platform, keys] of free) {
      expect(isBrowserKey(press(keys), platform), JSON.stringify(keys)).toBe(false);
    }
  });
});

describe("shortcutLabel", () => {
  it("names the keys in the UI language and as symbols on macOS", () => {
    const de = createTranslator("de");
    const en = createTranslator("en");
    expect(shortcutLabel("bold", "windows", de)).toBe("Strg+B");
    expect(shortcutLabel("strike", "windows", de)).toBe("Strg+Umschalt+X");
    expect(shortcutLabel("newNote", "linux", en)).toBe("Ctrl+N");
    expect(shortcutLabel("strike", "mac", en)).toBe("⇧⌘X");
    expect(shortcutLabel("bullet", "windows", de)).toBe("Strg+Umschalt+8");
    expect(shortcutLabel("task", "mac", en)).toBe("⇧⌘9");
  });

  it("tells the platform from the user agent", () => {
    expect(platformOf("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/130")).toBe("windows");
    expect(platformOf("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0)")).toBe("mac");
    expect(platformOf("Mozilla/5.0 (X11; Linux x86_64)")).toBe("linux");
  });
});

/**
 * The key press a label names, read back from it: "Strg+Umschalt+N" (or "⇧⌘N" on macOS) is Ctrl
 * (Cmd), Shift and N.
 */
function pressOf(label: string, platform: Platform, t: ReturnType<typeof createTranslator>) {
  const mac = platform === "mac";
  // The macOS symbols stand one per character before the key, without a separator.
  const parts = mac ? (label.match(/./gu) ?? []) : label.split("+");
  const key = parts.at(-1) ?? "";
  const shift = parts.includes(mac ? "⇧" : t("key.shift"));
  const command = parts.includes(mac ? "⌘" : t("key.ctrl"));
  return press({
    key: shift ? key.toUpperCase() : key.toLowerCase(),
    code: /^[0-9]$/.test(key) ? `Digit${key}` : `Key${key}`,
    ctrl: command && !mac,
    meta: command && mac,
    shift,
  });
}

describe("labels and bindings", () => {
  const platforms: Platform[] = ["windows", "mac", "linux"];
  const de = createTranslator("de");

  it("name exactly the key press that triggers the action", () => {
    for (const platform of platforms) {
      for (const action of ["newNote", "bold", "italic", "strike", "bullet", "task"] as const) {
        const keys = pressOf(shortcutLabel(action, platform, de), platform, de);
        expect(matchNoteShortcut(keys, platform), `${platform} ${action}`).toBe(action);
      }
      const quick = pressOf(hubShortcutLabel("quickNote", platform, de), platform, de);
      expect(matchHubShortcut(quick, platform), platform).toBe("quickNote");
      const sidebar = pressOf(sidebarShortcutLabel(platform, de), platform, de);
      expect(matchSidebarShortcut(sidebar, platform), platform).toBe(true);
      for (const position of [1, 2, 3]) {
        const level = pressOf(levelShortcutLabel(position, platform, de), platform, de);
        expect(matchLevelShortcut(level, platform), `${platform} ${String(position)}`).toBe(
          position,
        );
      }
    }
  });

  it("never name Ctrl and a letter alone for the notes area", () => {
    for (const platform of platforms) {
      expect(hubShortcutLabel("quickNote", platform, de)).toMatch(/Umschalt|⇧/);
      expect(sidebarShortcutLabel(platform, de)).toMatch(/Umschalt|⇧/);
    }
    expect(hubShortcutLabel("quickNote", "windows", de)).toBe("Strg+Umschalt+N");
    expect(hubShortcutLabel("quickNote", "mac", de)).toBe("⇧⌘N");
  });
});

describe("the command search (ADR 0059)", () => {
  const de = createTranslator("de");

  it("opens with Ctrl+K unless a link takes it, and always with Ctrl+Shift+P", () => {
    const k = { key: "k", code: "KeyK" };
    const p = { key: "P", code: "KeyP", shift: true };
    for (const platform of ["windows", "linux"] as const) {
      expect(matchPaletteShortcut(press({ ...k, ctrl: true }), platform)).toBe("unlessLink");
      expect(matchPaletteShortcut(press({ ...p, ctrl: true }), platform)).toBe("always");
    }
    expect(matchPaletteShortcut(press({ ...k, meta: true }), "mac")).toBe("unlessLink");
    expect(matchPaletteShortcut(press({ ...p, meta: true }), "mac")).toBe("always");
    // By the letter; the Cyrillic layout falls back to the key's place.
    expect(matchPaletteShortcut(press({ key: "л", code: "KeyK", ctrl: true }), "windows")).toBe(
      "unlessLink",
    );
  });

  it("leaves typing, other chords and AltGr alone", () => {
    const free: [Platform, Press][] = [
      ["windows", { key: "k", code: "KeyK" }],
      ["windows", { key: "K", code: "KeyK", ctrl: true, shift: true }],
      ["windows", { key: "k", code: "KeyK", ctrl: true, alt: true }],
      ["windows", { key: "p", code: "KeyP", ctrl: true }],
      ["mac", { key: "k", code: "KeyK", ctrl: true }],
    ];
    for (const [platform, keys] of free) {
      expect(matchPaletteShortcut(press(keys), platform), JSON.stringify(keys)).toBeNull();
    }
  });

  it("shares its second key with nothing in a note or the notes area", () => {
    const keys = press({ key: "P", code: "KeyP", ctrl: true, shift: true });
    expect(matchNoteShortcut(keys, "windows")).toBeNull();
    expect(matchHubShortcut(keys, "windows")).toBeNull();
    expect(matchPrintShortcut(keys, "windows")).toBe(false);
    expect(matchFindShortcut(keys, "windows")).toBeNull();
    expect(matchChatShortcut(keys, "windows")).toBe(false);
  });

  it("names exactly the keys that open it", () => {
    for (const platform of ["windows", "mac", "linux"] as const) {
      const { short, always } = paletteShortcutLabels(platform, de);
      expect(matchPaletteShortcut(pressOf(short, platform, de), platform)).toBe("unlessLink");
      expect(matchPaletteShortcut(pressOf(always, platform, de), platform)).toBe("always");
    }
  });

  it("chooses with the arrows, Home and End, and leaves everything else to the field", () => {
    const keys = ["ArrowUp", "ArrowDown", "Home", "End", "Enter", "Escape", "a", "ArrowLeft"];
    expect(keys.map((key) => matchPaletteKey(press({ key })))).toEqual([
      "up",
      "down",
      "first",
      "last",
      "run",
      "close",
      null,
      null,
    ]);
    // Shift+Home selects in the field.
    expect(matchPaletteKey(press({ key: "Home", shift: true }))).toBeNull();
  });
});

describe("folding and the focus mode (ADR 0063)", () => {
  it("folds with the dot as typed, wherever its key is", () => {
    expect(matchFoldShortcut(press({ key: ".", code: "Period", ctrl: true }), "windows")).toBe(
      true,
    );
    // French: the dot needs Shift and has another key.
    const french = { key: ".", code: "Comma", ctrl: true, shift: true };
    expect(matchFoldShortcut(press(french), "linux")).toBe(true);
    expect(matchFoldShortcut(press({ key: ".", code: "Period", meta: true }), "mac")).toBe(true);
    for (const keys of [
      { key: "." },
      { key: ".", ctrl: true, alt: true },
      { key: ":", ctrl: true },
    ]) {
      expect(matchFoldShortcut(press(keys), "windows"), JSON.stringify(keys)).toBe(false);
    }
  });

  it("switches the focus mode with F11 alone, on macOS with Shift+Cmd+F", () => {
    expect(matchFocusShortcut(press({ key: "F11" }), "windows")).toBe(true);
    expect(matchFocusShortcut(press({ key: "F11" }), "linux")).toBe(true);
    for (const more of [{ ctrl: true }, { shift: true }, { alt: true }, { meta: true }]) {
      expect(matchFocusShortcut(press({ key: "F11", ...more }), "windows")).toBe(false);
    }
    const mac = press({ key: "f", code: "KeyF", shift: true, meta: true });
    expect(matchFocusShortcut(mac, "mac")).toBe(true);
    expect(matchFindShortcut(mac, "mac")).toBeNull();
    expect(matchFocusShortcut(press({ key: "F11" }), "mac")).toBe(false);
  });

  it("names both keys", () => {
    const t = createTranslator("de");
    expect(foldShortcutLabel("windows", t)).toBe("Strg+.");
    expect(foldShortcutLabel("mac", t)).toBe("\u2318.");
    expect(focusShortcutLabel("windows", t)).toBe("F11");
    expect(focusShortcutLabel("mac", t)).toBe("\u21e7\u2318F");
  });
});

describe("printing (ADR 0037)", () => {
  const de = createTranslator("de");

  it("prints with Ctrl+P, Cmd+P on macOS, and by the letter on other layouts", () => {
    expect(matchPrintShortcut(press({ key: "p", code: "KeyP", ctrl: true }), "windows")).toBe(true);
    expect(matchPrintShortcut(press({ key: "p", code: "KeyP", ctrl: true }), "linux")).toBe(true);
    expect(matchPrintShortcut(press({ key: "p", code: "KeyP", meta: true }), "mac")).toBe(true);
    // Dvorak has its P on QWERTY's R; the Cyrillic layout falls back to the key's place.
    expect(matchPrintShortcut(press({ key: "p", code: "KeyR", ctrl: true }), "windows")).toBe(true);
    expect(matchPrintShortcut(press({ key: "з", code: "KeyP", ctrl: true }), "windows")).toBe(true);
  });

  it("leaves typing, other chords and AltGr alone", () => {
    const free: [Platform, Press][] = [
      ["windows", { key: "p", code: "KeyP" }],
      ["windows", { key: "P", code: "KeyP", ctrl: true, shift: true }],
      ["windows", { key: "p", code: "KeyP", ctrl: true, alt: true }],
      ["windows", { key: "p", code: "KeyP", meta: true }],
      ["mac", { key: "p", code: "KeyP", ctrl: true }],
    ];
    for (const [platform, keys] of free) {
      expect(matchPrintShortcut(press(keys), platform), JSON.stringify(keys)).toBe(false);
    }
  });

  it("is no key of the editor's formatting", () => {
    expect(matchNoteShortcut(press({ key: "p", code: "KeyP", ctrl: true }), "windows")).toBeNull();
  });

  it("keeps the WebView's own print of the whole window caught", () => {
    expect(isBrowserKey(press({ key: "p", code: "KeyP", ctrl: true }), "windows")).toBe(true);
  });

  it("names exactly the key that prints", () => {
    for (const platform of ["windows", "mac", "linux"] as const) {
      const keys = pressOf(printShortcutLabel(platform, de), platform, de);
      expect(matchPrintShortcut(keys, platform), platform).toBe(true);
    }
    expect(printShortcutLabel("windows", de)).toBe("Strg+P");
    expect(printShortcutLabel("mac", de)).toBe("⌘P");
  });
});

describe("notes area shortcuts", () => {
  it("start a quick note with Ctrl+Shift+N and rename with F2", () => {
    expect(
      matchHubShortcut(press({ key: "N", code: "KeyN", ctrl: true, shift: true }), "windows"),
    ).toBe("quickNote");
    expect(
      matchHubShortcut(press({ key: "N", code: "KeyN", meta: true, shift: true }), "mac"),
    ).toBe("quickNote");
    expect(matchHubShortcut(press({ key: "F2", code: "F2" }), "linux")).toBe("rename");
  });

  it("leave everything else to the text fields", () => {
    // Ctrl+N alone stays free, and AltGr (Ctrl+Alt) never triggers a shortcut.
    expect(matchHubShortcut(press({ key: "n", code: "KeyN", ctrl: true }), "windows")).toBeNull();
    expect(
      matchHubShortcut(
        press({ key: "N", code: "KeyN", ctrl: true, shift: true, alt: true }),
        "windows",
      ),
    ).toBeNull();
    expect(matchHubShortcut(press({ key: "F2", code: "F2", shift: true }), "windows")).toBeNull();
    // On a Cyrillic layout the key position counts.
    expect(
      matchHubShortcut(press({ key: "Т", code: "KeyN", ctrl: true, shift: true }), "linux"),
    ).toBe("quickNote");
  });

  it("name their keys", () => {
    const de = createTranslator("de");
    expect(hubShortcutLabel("quickNote", "windows", de)).toBe("Strg+Umschalt+N");
    expect(hubShortcutLabel("quickNote", "mac", de)).toBe("⇧⌘N");
    expect(hubShortcutLabel("rename", "windows", de)).toBe("F2");
  });
});

describe("row shortcuts", () => {
  it("delete with Delete and open the row menu with the menu key or Shift+F10", () => {
    expect(matchRowShortcut(press({ key: "Delete", code: "Delete" }))).toBe("delete");
    expect(matchRowShortcut(press({ key: "ContextMenu", code: "ContextMenu" }))).toBe("menu");
    expect(matchRowShortcut(press({ key: "F10", code: "F10", shift: true }))).toBe("menu");
  });

  it("leave other keys and modified ones alone", () => {
    expect(matchRowShortcut(press({ key: "F10", code: "F10" }))).toBeNull();
    expect(
      matchRowShortcut(press({ key: "F10", code: "F10", shift: true, ctrl: true })),
    ).toBeNull();
    expect(matchRowShortcut(press({ key: "Delete", code: "Delete", shift: true }))).toBeNull();
    expect(matchRowShortcut(press({ key: "Delete", code: "Delete", ctrl: true }))).toBeNull();
    expect(matchRowShortcut(press({ key: "Backspace", code: "Backspace" }))).toBeNull();
    expect(matchRowShortcut(press({ key: "Enter", code: "Enter" }))).toBeNull();
  });
});

describe("color row shortcuts", () => {
  it("renames with F2 and opens the color's menu with the menu key or Shift+F10", () => {
    expect(matchColorRowShortcut(press({ key: "F2", code: "F2" }))).toBe("rename");
    expect(matchColorRowShortcut(press({ key: "ContextMenu", code: "ContextMenu" }))).toBe("menu");
    expect(matchColorRowShortcut(press({ key: "F10", code: "F10", shift: true }))).toBe("menu");
  });

  it("leaves Delete, modified F2 and other keys alone", () => {
    expect(matchColorRowShortcut(press({ key: "Delete", code: "Delete" }))).toBeNull();
    expect(matchColorRowShortcut(press({ key: "F2", code: "F2", ctrl: true }))).toBeNull();
    expect(matchColorRowShortcut(press({ key: "Enter", code: "Enter" }))).toBeNull();
  });
});

describe("category shortcuts", () => {
  it("are those of a color row: F2 renames, the menu keys open its menu, no Ctrl+letter", () => {
    expect(matchCategoryShortcut(press({ key: "F2", code: "F2" }))).toBe("rename");
    expect(matchCategoryShortcut(press({ key: "ContextMenu", code: "ContextMenu" }))).toBe("menu");
    expect(matchCategoryShortcut(press({ key: "F10", code: "F10", shift: true }))).toBe("menu");
    expect(matchCategoryShortcut(press({ key: "k", code: "KeyK", ctrl: true }))).toBeNull();
    expect(matchCategoryShortcut(press({ key: "Delete", code: "Delete" }))).toBeNull();
  });
});

describe("the app menu's edit labels", () => {
  const t = createTranslator("de");

  it("names the editor's own keys per platform", () => {
    expect(editShortcutLabel("undo", "windows", t)).toBe("Strg+Z");
    expect(editShortcutLabel("redo", "linux", t)).toBe("Strg+Y");
    expect(editShortcutLabel("selectAll", "windows", t)).toBe("Strg+A");
    expect(editShortcutLabel("undo", "mac", t)).toBe("⌘Z");
    expect(editShortcutLabel("redo", "mac", t)).toBe("⇧⌘Z");
  });
});

describe("level and sidebar shortcuts", () => {
  it("choose a level with Ctrl+1 to Ctrl+3, by the key's position", () => {
    expect(matchLevelShortcut(press({ key: "1", code: "Digit1", ctrl: true }), "windows")).toBe(1);
    expect(matchLevelShortcut(press({ key: "3", code: "Digit3", ctrl: true }), "linux")).toBe(3);
    expect(matchLevelShortcut(press({ key: "2", code: "Digit2", meta: true }), "mac")).toBe(2);
    // French layout: the digit row types "&" without Shift; the position still counts.
    expect(matchLevelShortcut(press({ key: "&", code: "Digit1", ctrl: true }), "windows")).toBe(1);
  });

  it("leave Ctrl+0, Ctrl+4 and up, Ctrl+Shift+digit, AltGr and plain digits alone", () => {
    for (const digit of ["0", "4", "9"]) {
      expect(
        matchLevelShortcut(press({ key: digit, code: `Digit${digit}`, ctrl: true }), "windows"),
      ).toBeNull();
    }
    // Ctrl+Shift+8 and 9 are the editor's lists.
    expect(
      matchLevelShortcut(press({ key: "(", code: "Digit9", ctrl: true, shift: true }), "windows"),
    ).toBeNull();
    expect(
      matchLevelShortcut(press({ key: "!", code: "Digit1", ctrl: true, shift: true }), "windows"),
    ).toBeNull();
    expect(
      matchLevelShortcut(press({ key: "2", code: "Digit2", ctrl: true, alt: true }), "windows"),
    ).toBeNull();
    expect(matchLevelShortcut(press({ key: "2", code: "Digit2" }), "windows")).toBeNull();
    expect(matchLevelShortcut(press({ key: "2", code: "Digit2", ctrl: true }), "mac")).toBeNull();
    expect(matchLevelShortcut(press({ key: "a", code: "KeyA", ctrl: true }), "windows")).toBeNull();
  });

  it("show or fold the sidebar with Ctrl+Shift+S, never with Ctrl+B (bold) or Ctrl+S", () => {
    const sidebar = (p: Press, platform: Platform = "windows") =>
      matchSidebarShortcut(press(p), platform);
    expect(sidebar({ key: "S", code: "KeyS", ctrl: true, shift: true })).toBe(true);
    expect(sidebar({ key: "S", code: "KeyS", meta: true, shift: true }, "mac")).toBe(true);
    // Cyrillic layout: the key's position counts.
    expect(sidebar({ key: "Ы", code: "KeyS", ctrl: true, shift: true }, "linux")).toBe(true);
    expect(sidebar({ key: "s", code: "KeyS", ctrl: true })).toBe(false);
    expect(sidebar({ key: "b", code: "KeyB", ctrl: true })).toBe(false);
    expect(sidebar({ key: "S", code: "KeyS", ctrl: true, shift: true, alt: true })).toBe(false);
    expect(sidebar({ key: "S", code: "KeyS", ctrl: true, shift: true }, "mac")).toBe(false);
    // The editor's and the notes area's own keys are not the sidebar's.
    const shiftS = press({ key: "S", code: "KeyS", ctrl: true, shift: true });
    expect(matchNoteShortcut(shiftS, "windows")).toBeNull();
    expect(matchHubShortcut(shiftS, "windows")).toBeNull();
    expect(isBrowserKey(shiftS, "windows")).toBe(false);
  });

  it("move between the level tabs with Left, Right, Home and End, wrapping at the ends", () => {
    const key = (name: string) => press({ key: name });
    expect(tabTarget(key("ArrowRight"), 0, 3)).toBe(1);
    expect(tabTarget(key("ArrowRight"), 2, 3)).toBe(0);
    expect(tabTarget(key("ArrowLeft"), 0, 3)).toBe(2);
    expect(tabTarget(key("Home"), 2, 3)).toBe(0);
    expect(tabTarget(key("End"), 0, 3)).toBe(2);
    expect(tabTarget(key("ArrowDown"), 1, 3)).toBeNull();
    expect(tabTarget(press({ key: "ArrowRight", shift: true }), 1, 3)).toBeNull();
    expect(tabTarget(key("ArrowRight"), 0, 0)).toBeNull();
  });

  it("name their keys", () => {
    const de = createTranslator("de");
    expect(levelShortcutLabel(3, "windows", de)).toBe("Strg+3");
    expect(levelShortcutLabel(1, "mac", de)).toBe("⌘1");
    expect(sidebarShortcutLabel("windows", de)).toBe("Strg+Umschalt+S");
    expect(sidebarShortcutLabel("mac", de)).toBe("⇧⌘S");
  });

  it("move through the entries with the arrow keys, Home and End, wrapping at the ends", () => {
    const key = (k: string, extra: Press = {}) => press({ key: k, ...extra });
    expect(sidebarTarget(key("ArrowDown"), 0, 4)).toBe(1);
    expect(sidebarTarget(key("ArrowRight"), 3, 4)).toBe(0);
    expect(sidebarTarget(key("ArrowUp"), 0, 4)).toBe(3);
    expect(sidebarTarget(key("ArrowLeft"), 2, 4)).toBe(1);
    expect(sidebarTarget(key("Home"), 2, 4)).toBe(0);
    expect(sidebarTarget(key("End"), 0, 4)).toBe(3);
    // From outside the entries the first or the last one.
    expect(sidebarTarget(key("ArrowDown"), -1, 4)).toBe(0);
    expect(sidebarTarget(key("ArrowUp"), -1, 4)).toBe(3);
    expect(sidebarTarget(key("Enter"), 0, 4)).toBeNull();
    expect(sidebarTarget(key("ArrowDown", { shift: true }), 0, 4)).toBeNull();
    expect(sidebarTarget(key("ArrowDown"), 0, 0)).toBeNull();
  });
});

describe("look switch keys", () => {
  it("move the choice with the arrow keys, Home and End, wrapping at the ends", () => {
    const key = (k: string, extra: Press = {}) => press({ key: k, ...extra });
    expect(radioTarget(key("ArrowRight"), 0, 3)).toBe(1);
    expect(radioTarget(key("ArrowDown"), 2, 3)).toBe(0);
    expect(radioTarget(key("ArrowLeft"), 0, 3)).toBe(2);
    expect(radioTarget(key("ArrowUp"), 1, 3)).toBe(0);
    expect(radioTarget(key("Home"), 2, 3)).toBe(0);
    expect(radioTarget(key("End"), 0, 3)).toBe(2);
    expect(radioTarget(key("Enter"), 0, 3)).toBeNull();
    expect(radioTarget(key("ArrowRight", { ctrl: true }), 0, 3)).toBeNull();
    expect(radioTarget(key("ArrowRight"), 0, 0)).toBeNull();
  });

  it("swap Left and Right in a right-to-left page", () => {
    const key = (k: string) => press({ key: k });
    expect(radioTarget(key("ArrowLeft"), 0, 3, true)).toBe(1);
    expect(radioTarget(key("ArrowRight"), 0, 3, true)).toBe(2);
  });
});

describe("the key combination for a new note anywhere (ADR 0012)", () => {
  const de = createTranslator("de");
  const en = createTranslator("en");

  it("is offered as Win+Alt+N first, Win+Shift+Alt+N and off", () => {
    expect(NEW_NOTE_SHORTCUTS).toEqual(["win-alt-n", "win-shift-alt-n", "off"]);
  });

  it("names its keys per platform, the Windows key as Cmd on macOS", () => {
    expect(newNoteShortcutLabel("win-alt-n", "windows", en)).toBe("Win+Alt+N");
    expect(newNoteShortcutLabel("win-shift-alt-n", "windows", de)).toBe("Win+Umschalt+Alt+N");
    expect(newNoteShortcutLabel("win-alt-n", "linux", en)).toBe("Super+Alt+N");
    expect(newNoteShortcutLabel("win-alt-n", "mac", en)).toBe("⌥⌘N");
    expect(newNoteShortcutLabel("win-shift-alt-n", "mac", en)).toBe("⌥⇧⌘N");
    for (const platform of ["windows", "mac", "linux"] as const) {
      expect(newNoteShortcutLabel("off", platform, en)).toBeNull();
    }
  });

  /** Ctrl+Alt is AltGr on Windows: no choice may be named with Ctrl, so none can swallow "ń". */
  it("never names Ctrl, which with Alt would be AltGr", () => {
    for (const choice of NEW_NOTE_SHORTCUTS) {
      expect(newNoteShortcutLabel(choice, "windows", en) ?? "").not.toContain("Ctrl");
    }
  });
});

describe("the quick search and the note from the clipboard (ADR 0017)", () => {
  const de = createTranslator("de");
  const en = createTranslator("en");

  it("are offered with Win+Alt first, then with Shift, then off", () => {
    expect(QUICK_SEARCH_SHORTCUTS).toEqual(["win-alt-f", "win-shift-alt-f", "off"]);
    expect(CLIPBOARD_NOTE_SHORTCUTS).toEqual(["win-alt-v", "win-shift-alt-v", "off"]);
  });

  it("name their keys per platform", () => {
    expect(quickSearchShortcutLabel("win-alt-f", "windows", en)).toBe("Win+Alt+F");
    expect(quickSearchShortcutLabel("win-shift-alt-f", "windows", de)).toBe("Win+Umschalt+Alt+F");
    expect(quickSearchShortcutLabel("win-alt-f", "linux", en)).toBe("Super+Alt+F");
    expect(quickSearchShortcutLabel("win-shift-alt-f", "mac", en)).toBe("⌥⇧⌘F");
    expect(clipboardNoteShortcutLabel("win-alt-v", "windows", en)).toBe("Win+Alt+V");
    expect(clipboardNoteShortcutLabel("win-shift-alt-v", "windows", en)).toBe("Win+Shift+Alt+V");
    expect(clipboardNoteShortcutLabel("win-alt-v", "mac", en)).toBe("⌥⌘V");
    expect(inboxShortcutLabel("win-alt-i", "windows", en)).toBe("Win+Alt+I");
    expect(inboxShortcutLabel("win-shift-alt-i", "mac", en)).toBe("⌥⇧⌘I");
    expect(inboxShortcutLabel("off", "windows", en)).toBeNull();
    expect(quickSearchShortcutLabel("off", "windows", en)).toBeNull();
    expect(clipboardNoteShortcutLabel("off", "linux", en)).toBeNull();
  });

  it("never share a key with each other or with the new note, and never name Ctrl", () => {
    const labels = [
      ...NEW_NOTE_SHORTCUTS.map((choice) => newNoteShortcutLabel(choice, "windows", en)),
      ...QUICK_SEARCH_SHORTCUTS.map((choice) => quickSearchShortcutLabel(choice, "windows", en)),
      ...CLIPBOARD_NOTE_SHORTCUTS.map((choice) =>
        clipboardNoteShortcutLabel(choice, "windows", en),
      ),
      ...INBOX_SHORTCUTS.map((choice) => inboxShortcutLabel(choice, "windows", en)),
    ].filter((label): label is string => label !== null);
    expect(labels).toHaveLength(8);
    expect(new Set(labels).size).toBe(8);
    for (const label of labels) {
      expect(label).not.toContain("Ctrl");
      expect(label.startsWith("Win+")).toBe(true);
    }
  });

  it("choose with Up and Down, open with Enter and close with Escape, plain keys only", () => {
    expect(matchSearchKey(press({ key: "ArrowUp" }))).toBe("up");
    expect(matchSearchKey(press({ key: "ArrowDown" }))).toBe("down");
    expect(matchSearchKey(press({ key: "Enter" }))).toBe("open");
    expect(matchSearchKey(press({ key: "Escape" }))).toBe("close");
    expect(matchSearchKey(press({ key: "Enter", alt: true }))).toBeNull();
    expect(matchSearchKey(press({ key: "ArrowDown", shift: true }))).toBeNull();
    expect(matchSearchKey(press({ key: "Escape", ctrl: true }))).toBeNull();
    expect(matchSearchKey(press({ key: "a" }))).toBeNull();
    expect(matchSearchKey(press({ key: "Home" }))).toBeNull();
  });
});

describe("the filter suggestions' keys (ADR 0025)", () => {
  it("choose with Up and Down, take with Enter or Tab, close with Escape, plain keys only", () => {
    expect(matchSuggestKey(press({ key: "ArrowUp" }))).toBe("up");
    expect(matchSuggestKey(press({ key: "ArrowDown" }))).toBe("down");
    expect(matchSuggestKey(press({ key: "Enter" }))).toBe("accept");
    expect(matchSuggestKey(press({ key: "Tab" }))).toBe("accept");
    expect(matchSuggestKey(press({ key: "Escape" }))).toBe("close");
    expect(matchSuggestKey(press({ key: "Tab", shift: true }))).toBeNull();
    expect(matchSuggestKey(press({ key: "Enter", ctrl: true }))).toBeNull();
    expect(matchSuggestKey(press({ key: "a" }))).toBeNull();
  });
});

describe("following a link to another note (ADR 0016)", () => {
  const click = (p: {
    ctrl?: boolean;
    meta?: boolean;
    alt?: boolean;
    shift?: boolean;
    button?: number;
  }) => ({
    ctrlKey: p.ctrl ?? false,
    metaKey: p.meta ?? false,
    altKey: p.alt ?? false,
    shiftKey: p.shift ?? false,
    button: p.button ?? 0,
  });

  it("opens with Ctrl+click, Cmd+click on macOS, never a plain click", () => {
    expect(isFollowClick(click({ ctrl: true }), "windows")).toBe(true);
    expect(isFollowClick(click({ ctrl: true }), "linux")).toBe(true);
    expect(isFollowClick(click({ meta: true }), "mac")).toBe(true);
    expect(isFollowClick(click({}), "windows")).toBe(false);
    expect(isFollowClick(click({ meta: true }), "windows")).toBe(false);
    expect(isFollowClick(click({ ctrl: true }), "mac")).toBe(false);
    // AltGr is Ctrl+Alt on Windows; Shift extends a selection; the right button opens menus.
    expect(isFollowClick(click({ ctrl: true, alt: true }), "windows")).toBe(false);
    expect(isFollowClick(click({ ctrl: true, shift: true }), "windows")).toBe(false);
    expect(isFollowClick(click({ ctrl: true, button: 2 }), "windows")).toBe(false);
  });

  it("opens from the keyboard with Alt+Enter only, never Ctrl+letter", () => {
    expect(matchFollowLinkShortcut(press({ key: "Enter", alt: true }))).toBe(true);
    expect(matchFollowLinkShortcut(press({ key: "Enter" }))).toBe(false);
    // Ctrl+Enter is CodeMirror's blank line below; AltGr+Enter is not Alt+Enter.
    expect(matchFollowLinkShortcut(press({ key: "Enter", ctrl: true }))).toBe(false);
    expect(matchFollowLinkShortcut(press({ key: "Enter", ctrl: true, alt: true }))).toBe(false);
    expect(matchFollowLinkShortcut(press({ key: "Enter", alt: true, shift: true }))).toBe(false);
    expect(matchFollowLinkShortcut(press({ key: "o", alt: true }))).toBe(false);
  });

  it("names the keys per platform and language", () => {
    expect(followLinkLabels("windows", createTranslator("de"))).toEqual({
      click: "Klick",
      key: "Alt+Eingabe",
    });
    expect(followLinkLabels("mac", createTranslator("en"))).toEqual({
      click: "Click",
      key: "⌥↩",
    });
  });
});

describe("moving a card of the paper look (ADR 0039)", () => {
  it("takes Alt and an arrow key, and nothing beside them", () => {
    const alt = (key: string, extra: Partial<KeyInfo> = {}): KeyInfo => ({
      key,
      code: key,
      altKey: true,
      ctrlKey: false,
      shiftKey: false,
      metaKey: false,
      ...extra,
    });
    expect(
      ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].map((k) => matchMoveShortcut(alt(k))),
    ).toEqual(["up", "down", "left", "right"]);
    expect(matchMoveShortcut(alt("Enter"))).toBeNull();
    for (const extra of [
      { altKey: false },
      { ctrlKey: true },
      { shiftKey: true },
      { metaKey: true },
    ]) {
      expect(matchMoveShortcut(alt("ArrowUp", extra))).toBeNull();
    }
    expect(arrowDirection(alt("ArrowUp"))).toBeNull();
    expect(arrowDirection(alt("ArrowUp", { altKey: false }))).toBe("up");
  });

  it("names the keys", () => {
    const de = createTranslator("de");
    expect(moveShortcutLabel("windows", de)).toBe("Alt+Pfeiltaste");
    expect(moveShortcutLabel("mac", de)).toBe("⌥Pfeiltaste");
  });
});

describe("the keys of a selection of notes (ADR 0033)", () => {
  const de = createTranslator("de");
  const key = (p: Press, platform: Platform = "windows") =>
    matchSelectionShortcut(press(p), platform);

  it("extends with Shift and an arrow key, in the direction the arrow points", () => {
    expect(key({ key: "ArrowUp", shift: true })).toBe("extendUp");
    expect(key({ key: "ArrowDown", shift: true })).toBe("extendDown");
    expect(key({ key: "ArrowLeft", shift: true })).toBe("extendLeft");
    expect(key({ key: "ArrowRight", shift: true })).toBe("extendRight");
    // Without Shift the arrows only move the focus; with Ctrl or Alt they are not ours.
    expect(key({ key: "ArrowDown" })).toBeNull();
    expect(key({ key: "ArrowDown", shift: true, ctrl: true })).toBeNull();
    expect(key({ key: "ArrowDown", shift: true, alt: true })).toBeNull();
  });

  it("toggles with Ctrl+Space (Cmd+Return on macOS) and never with Space alone", () => {
    expect(key({ key: " ", code: "Space", ctrl: true })).toBe("toggle");
    // Cmd+Space is Spotlight and Ctrl+Space the input source on macOS: never ours there.
    expect(key({ key: " ", code: "Space", meta: true }, "mac")).toBeNull();
    expect(key({ key: " ", code: "Space", ctrl: true }, "mac")).toBeNull();
    expect(key({ key: "Enter", code: "Enter", meta: true }, "mac")).toBe("toggle");
    expect(key({ key: "Enter", code: "Enter", meta: true, shift: true }, "mac")).toBeNull();
    expect(key({ key: "Enter", code: "Enter" }, "mac")).toBeNull();
    expect(key({ key: "Enter", code: "Enter", ctrl: true })).toBeNull();
    expect(key({ key: "a", code: "KeyA", meta: true }, "mac")).toBe("all");
    expect(key({ key: " ", code: "Space", ctrl: true }, "linux")).toBe("toggle");
    // Space alone presses the row's button, which opens the note.
    expect(key({ key: " ", code: "Space" })).toBeNull();
    expect(key({ key: " ", code: "Space", meta: true })).toBeNull();
    expect(key({ key: " ", code: "Space", ctrl: true, shift: true })).toBeNull();
    expect(key({ key: " ", code: "Space", ctrl: true, alt: true })).toBeNull();
  });

  it("selects everything with Ctrl+A, by the letter's position on other layouts too", () => {
    expect(key({ key: "a", code: "KeyA", ctrl: true })).toBe("all");
    expect(key({ key: "a", code: "KeyA", meta: true }, "mac")).toBe("all");
    expect(key({ key: "ф", code: "KeyA", ctrl: true })).toBe("all");
    expect(key({ key: "a", code: "KeyA", ctrl: true, shift: true })).toBeNull();
    expect(key({ key: "a", code: "KeyA", ctrl: true, alt: true })).toBeNull();
    expect(key({ key: "a", code: "KeyA" })).toBeNull();
    expect(key({ key: "a", code: "KeyA", meta: true })).toBeNull();
  });

  it("clears with Escape alone", () => {
    expect(key({ key: "Escape" })).toBe("clear");
    expect(key({ key: "Escape", shift: true })).toBeNull();
    expect(key({ key: "Escape", ctrl: true })).toBeNull();
  });

  it("leaves every other key alone", () => {
    expect(key({ key: "Enter" })).toBeNull();
    expect(key({ key: "Delete" })).toBeNull();
    expect(key({ key: "F10", shift: true })).toBeNull();
    expect(key({ key: "b", code: "KeyB", ctrl: true })).toBeNull();
  });

  it("tells the clicks apart: Ctrl toggles, Shift selects a range, both add a range", () => {
    const click = (
      p: Partial<Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey", boolean>>,
      button = 0,
      platform: Platform = "windows",
    ) =>
      selectionClick(
        { ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, button, ...p },
        platform,
      );
    expect(click({ ctrlKey: true })).toBe("toggle");
    expect(click({ metaKey: true }, 0, "mac")).toBe("toggle");
    expect(click({ shiftKey: true })).toBe("range");
    expect(click({ ctrlKey: true, shiftKey: true })).toBe("rangeAdd");
    expect(click({ metaKey: true, shiftKey: true }, 0, "mac")).toBe("rangeAdd");
    // A plain click opens the note; the other platform's key, AltGr and other buttons are not ours.
    expect(click({})).toBeNull();
    expect(click({ metaKey: true })).toBeNull();
    expect(click({ ctrlKey: true }, 0, "mac")).toBeNull();
    expect(click({ ctrlKey: true, altKey: true })).toBeNull();
    expect(click({ ctrlKey: true }, 2)).toBeNull();
    expect(click({ shiftKey: true, altKey: true })).toBeNull();
  });

  it("names the keys per platform for the shortcuts dialog", () => {
    expect(selectionKeyLabels("windows", de)).toEqual({
      toggleClick: "Strg+Klick",
      toggleKey: "Strg+Leertaste",
      rangeClick: "Umschalt+Klick",
      rangeKey: "Umschalt+Pfeiltaste",
      all: "Strg+A",
      clear: "Esc",
    });
    expect(selectionKeyLabels("mac", createTranslator("en"))).toEqual({
      toggleClick: "⌘Click",
      toggleKey: "⌘↩",
      rangeClick: "⇧Click",
      rangeKey: "⇧Arrow key",
      all: "⌘A",
      clear: "Esc",
    });
  });

  it("never claims a Ctrl+letter for a text field: the list asks for it by its focus", () => {
    // The keys are matched here; useNotesArea.tsx applies them only to a key typed on a row.
    expect(matchHubShortcut(press({ key: "a", code: "KeyA", ctrl: true }), "windows")).toBeNull();
    expect(matchNoteShortcut(press({ key: "a", code: "KeyA", ctrl: true }), "windows")).toBeNull();
  });
});

describe("the text size keys (ADR 0042)", () => {
  const match = (key: string, code: string, extra: Partial<KeyInfo> = {}) =>
    matchTextSizeShortcut(
      { key, code, ctrlKey: true, shiftKey: false, altKey: false, metaKey: false, ...extra },
      "windows",
    );

  it.each([
    ["German plus", "+", "BracketRight", false],
    ["US plus with Shift", "+", "Equal", true],
    ["US equals without Shift", "=", "Equal", false],
    ["French plus with Shift", "+", "Equal", true],
    ["number pad", "+", "NumpadAdd", false],
  ])("enlarge: %s", (_name, key, code, shiftKey) => {
    expect(match(key, code, { shiftKey })).toBe("larger");
  });

  it.each([
    ["German minus", "-", "Slash", false],
    ["US minus", "-", "Minus", false],
    ["US minus with Shift", "_", "Minus", true],
    ["French minus on the 6", "-", "Digit6", false],
    ["number pad", "-", "NumpadSubtract", false],
  ])("reduce: %s", (_name, key, code, shiftKey) => {
    expect(match(key, code, { shiftKey })).toBe("smaller");
  });

  it("goes back to normal with 0, on every layout and the number pad", () => {
    expect(match("0", "Digit0")).toBe("reset");
    expect(match("à", "Digit0")).toBe("reset");
    expect(match("0", "Numpad0")).toBe("reset");
    // Num Lock off: Ctrl+Insert copies.
    expect(match("Insert", "Numpad0")).toBeNull();
    // German Shift+0 types "=": neither plus nor reset.
    expect(match("=", "Digit0", { shiftKey: true })).toBeNull();
  });

  it("never fires with AltGr, without Ctrl, or on the digits of the levels", () => {
    expect(match("+", "BracketRight", { altKey: true })).toBeNull();
    expect(match("-", "Slash", { altKey: true })).toBeNull();
    expect(match("+", "BracketRight", { ctrlKey: false })).toBeNull();
    for (const digit of ["1", "2", "3"]) expect(match(digit, `Digit${digit}`)).toBeNull();
  });

  it("takes Cmd on macOS", () => {
    const cmd = { key: "+", code: "Equal", shiftKey: true, altKey: false };
    expect(matchTextSizeShortcut({ ...cmd, metaKey: true, ctrlKey: false }, "mac")).toBe("larger");
    expect(matchTextSizeShortcut({ ...cmd, metaKey: false, ctrlKey: true }, "mac")).toBeNull();
  });

  it("is named in the UI language", () => {
    expect(textSizeShortcutLabel("windows", createTranslator("de"))).toBe(
      "Strg+Plus, Strg+Minus, Strg+0, Strg+Mausrad",
    );
  });
});

describe("matchMoveTabShortcut", () => {
  const key = (more: Partial<KeyboardEvent>) => ({
    key: "PageDown",
    code: "PageDown",
    ctrlKey: true,
    shiftKey: true,
    altKey: false,
    metaKey: false,
    ...more,
  });

  it("moves on with PageDown and back with PageUp, and leaves every other key alone", () => {
    expect(matchMoveTabShortcut(key({}))).toBe(1);
    expect(matchMoveTabShortcut(key({ key: "PageUp", code: "PageUp" }))).toBe(-1);
    for (const other of [
      { ctrlKey: false },
      { shiftKey: false },
      { altKey: true },
      { metaKey: true },
      { key: "Home", code: "Home" },
    ]) {
      expect(matchMoveTabShortcut(key(other))).toBeNull();
    }
  });
});

describe("matchTabShortcut", () => {
  const key = (more: Partial<KeyboardEvent>) => ({
    key: "Tab",
    code: "Tab",
    ctrlKey: true,
    shiftKey: false,
    altKey: false,
    metaKey: false,
    ...more,
  });

  it("steps forward with Ctrl+Tab and back with Shift, and leaves every other key alone", () => {
    expect(matchTabShortcut(key({}))).toBe(1);
    expect(matchTabShortcut(key({ shiftKey: true }))).toBe(-1);
    for (const other of [
      { ctrlKey: false },
      { altKey: true },
      { metaKey: true },
      { key: "n", code: "KeyN" },
    ]) {
      expect(matchTabShortcut(key(other))).toBeNull();
    }
  });
});

describe("the chat shortcut", () => {
  it("opens the chat with Ctrl+Shift+A, Shift+Cmd+A on macOS", () => {
    const chord = { key: "A", code: "KeyA", ctrl: true, shift: true };
    expect(matchChatShortcut(press(chord), "windows")).toBe(true);
    expect(matchChatShortcut(press({ ...chord, ctrl: false, meta: true }), "mac")).toBe(true);
  });

  it("leaves Ctrl+A and the note keys alone", () => {
    expect(matchChatShortcut(press({ key: "a", code: "KeyA", ctrl: true }), "windows")).toBe(false);
    expect(
      matchNoteShortcut(press({ key: "A", code: "KeyA", ctrl: true, shift: true }), "windows"),
    ).toBeNull();
  });
});

describe("the search in a note", () => {
  it("opens with Ctrl+F and Ctrl+H and goes on with F3", () => {
    const of = (p: Press) => matchFindShortcut(press(p), "windows");
    expect(of({ key: "f", ctrl: true })).toBe("find");
    expect(of({ key: "h", ctrl: true })).toBe("replace");
    expect(of({ key: "F3" })).toBe("next");
    expect(of({ key: "F3", shift: true })).toBe("previous");
    // By the letter of another layout, by the place of one without Latin letters.
    expect(of({ key: "а", code: "KeyF", ctrl: true })).toBe("find");
  });

  it("leaves every other key alone", () => {
    const of = (p: Press) => matchFindShortcut(press(p), "windows");
    // The heading.
    expect(of({ key: "H", code: "KeyH", ctrl: true, shift: true })).toBeNull();
    expect(of({ key: "g", ctrl: true })).toBeNull();
    expect(of({ key: "f" })).toBeNull();
    expect(of({ key: "f", ctrl: true, alt: true })).toBeNull();
    expect(of({ key: "F3", ctrl: true })).toBeNull();
  });

  it("keeps Cmd+H, which hides the app, on macOS", () => {
    const of = (p: Press) => matchFindShortcut(press(p), "mac");
    expect(of({ key: "f", meta: true })).toBe("find");
    expect(of({ key: "h", meta: true })).toBeNull();
    expect(of({ key: "ƒ", code: "KeyF", meta: true, alt: true })).toBe("replace");
    expect(of({ key: "g", meta: true })).toBe("next");
    expect(of({ key: "G", meta: true, shift: true })).toBe("previous");
    expect(of({ key: "f", ctrl: true })).toBeNull();
  });

  it("names its keys", () => {
    const de = createTranslator("de");
    const names = (platform: Platform) =>
      (["find", "replace", "next", "previous"] as const).map((action) =>
        findShortcutLabel(action, platform, de),
      );
    expect(names("windows")).toEqual(["Strg+F", "Strg+H", "F3", "Umschalt+F3"]);
    expect(names("mac")).toEqual(["⌘F", "⌥⌘F", "F3", "⇧F3"]);
  });

  it("knows the keys of its bar", () => {
    const of = (p: Press) => matchFindBarKey(press(p), "windows");
    expect(of({ key: "Enter" })).toBe("enter");
    expect(of({ key: "Enter", shift: true })).toBe("shiftEnter");
    expect(of({ key: "Escape" })).toBe("close");
    expect(of({ key: "z", ctrl: true })).toBe("undo");
    expect(of({ key: "Enter", ctrl: true })).toBeNull();
    expect(of({ key: "a" })).toBeNull();
  });
});

describe("matchTableBarShortcut", () => {
  const event = (more: Partial<KeyInfo>): KeyInfo => ({
    key: "F10",
    code: "F10",
    ctrlKey: false,
    shiftKey: false,
    altKey: true,
    metaKey: false,
    ...more,
  });

  it("is Alt+F10 and nothing else", () => {
    expect(matchTableBarShortcut(event({}))).toBe(true);
    for (const other of [{ altKey: false }, { ctrlKey: true }, { shiftKey: true }, { key: "F9" }]) {
      expect(matchTableBarShortcut(event(other))).toBe(false);
    }
  });
});

describe("the notes side by side (ADR 0071)", () => {
  const de = createTranslator("de");

  it("goes to the next and the previous pane with F6 and Shift+F6 everywhere", () => {
    for (const platform of ["windows", "mac", "linux"] as const) {
      expect(matchPaneShortcut(press({ key: "F6" }), platform)).toBe("next");
      expect(matchPaneShortcut(press({ key: "F6", shift: true }), platform)).toBe("previous");
      for (const more of [{ ctrl: true }, { alt: true }, { meta: true }]) {
        expect(matchPaneShortcut(press({ key: "F6", ...more }), platform)).toBeNull();
      }
    }
  });

  it("shows one note large with Shift+F11, which the focus mode leaves free", () => {
    const large = press({ key: "F11", shift: true });
    expect(matchPaneShortcut(large, "windows")).toBe("large");
    expect(matchFocusShortcut(large, "windows")).toBe(false);
    expect(matchPaneShortcut(press({ key: "F11" }), "windows")).toBeNull();
    // macOS keeps F11 for itself.
    expect(matchPaneShortcut(large, "mac")).toBeNull();
    const enter = { key: "Enter", alt: true, meta: true };
    expect(matchPaneShortcut(press(enter), "mac")).toBe("large");
    expect(matchPaneShortcut(press({ ...enter, shift: true }), "mac")).toBeNull();
    expect(matchPaneShortcut(press(enter), "windows")).toBeNull();
  });

  it("opens beside with Alt alone: Ctrl and Shift choose notes", () => {
    const click = { altKey: true, ctrlKey: false, metaKey: false, shiftKey: false };
    expect(isBesideClick(click)).toBe(true);
    for (const other of ["ctrlKey", "metaKey", "shiftKey"]) {
      expect(isBesideClick({ ...click, [other]: true })).toBe(false);
    }
    expect(isBesideClick({ ...click, altKey: false })).toBe(false);
    expect(matchBesideShortcut(press({ key: "Enter", alt: true }))).toBe(true);
    expect(matchBesideShortcut(press({ key: "Enter" }))).toBe(false);
    expect(matchBesideShortcut(press({ key: "a", alt: true }))).toBe(false);
  });

  it("names the keys per platform and language", () => {
    expect(paneShortcutLabel("next", "windows", de)).toBe("F6");
    expect(paneShortcutLabel("previous", "windows", de)).toBe("Umschalt+F6");
    expect(paneShortcutLabel("large", "windows", de)).toBe("Umschalt+F11");
    expect(paneShortcutLabel("previous", "mac", de)).toBe("⇧F6");
    expect(paneShortcutLabel("large", "mac", de)).toBe("⌥⌘↩");
    expect(besideLabels("windows", de)).toEqual({ click: "Alt+Klick", key: "Alt+Eingabe" });
    expect(besideLabels("mac", de)).toEqual({ click: "⌥Klick", key: "⌥↩" });
  });
});

describe("the preview of a link (ADR 0069)", () => {
  const de = createTranslator("de");
  const en = createTranslator("en");
  const press = {
    key: "Enter",
    code: "Enter",
    ctrlKey: false,
    metaKey: false,
    altKey: true,
    shiftKey: true,
  };

  it("is Alt+Shift+Enter, apart from following the link", () => {
    expect(matchPreviewLinkShortcut(press)).toBe(true);
    expect(matchPreviewLinkShortcut({ ...press, shiftKey: false })).toBe(false);
    expect(matchPreviewLinkShortcut({ ...press, ctrlKey: true })).toBe(false);
    expect(previewLinkShortcutLabel("windows", de)).toBe("Alt+Umschalt+Eingabe");
    expect(previewLinkShortcutLabel("mac", en)).toBe("⌥⇧↩");
  });
});

describe("the key of a note from a screen area", () => {
  it("is offered off and as two combinations of the Windows key", () => {
    const t = createTranslator("en");
    expect(SCREEN_CLIP_SHORTCUTS).toContain("off");
    expect(screenClipShortcutLabel("off", "windows", t)).toBeNull();
    expect(screenClipShortcutLabel("win-alt-s", "windows", t)).toBe("Win+Alt+S");
    expect(screenClipShortcutLabel("win-shift-alt-s", "windows", t)).toBe("Win+Shift+Alt+S");
  });
});

/* eslint-disable @typescript-eslint/no-deprecated -- WebKit tells it by the old code only. */
describe("endsComposition", () => {
  it("knows the key that ends a composition in both engines", () => {
    expect(endsComposition({ isComposing: true, keyCode: 13 })).toBe(true);
    expect(endsComposition({ isComposing: false, keyCode: 229 })).toBe(true);
    expect(endsComposition({ isComposing: false, keyCode: 13 })).toBe(false);
  });
});

describe("undo on the task board", () => {
  const press = (key: string, mods: Partial<KeyInfo>): KeyInfo => ({
    key,
    code: `Key${key.toUpperCase()}`,
    ctrlKey: false,
    shiftKey: false,
    altKey: false,
    metaKey: false,
    ...mods,
  });

  it("is the editor's keys and never AltGr", () => {
    expect(matchHistoryKey(press("z", { ctrlKey: true }), "windows")).toBe("undo");
    expect(matchHistoryKey(press("Z", { ctrlKey: true, shiftKey: true }), "linux")).toBe("redo");
    expect(matchHistoryKey(press("y", { ctrlKey: true }), "windows")).toBe("redo");
    expect(matchHistoryKey(press("z", { metaKey: true }), "mac")).toBe("undo");
    expect(matchHistoryKey(press("z", {}), "windows")).toBeNull();
    expect(matchHistoryKey(press("z", { ctrlKey: true, altKey: true }), "windows")).toBeNull();
  });
});
