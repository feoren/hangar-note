// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ENDED_BEFORE } from "./compositionTesting";
import type { OpenedNote, Status } from "./api";
import { seeded, slowDisk, timesIn } from "./appendDisk";
import { noteTone } from "./colors";
import type { EditorOptions } from "./editor";
import type { Look } from "./looks";
import { createTranslator, I18nContext } from "./i18n";
import { currentPlatform } from "./shortcuts";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const LABEL = `note-general-${ID}`;
const GENERAL = { path: null };

const note: OpenedNote = {
  folderKey: "general",
  path: null,
  id: ID,
  title: "Einkaufen",
  text: "Einkaufen",
  color: "lemon",
  onDesktop: true,
  onTop: false,
  autoTitled: false,
  version: "v1",
};

const writable: Status = { access: { state: "writable" }, rootKind: "development", project: null };

const api = vi.hoisted(() => {
  const handlers = new Map<string, () => void>();
  const listener = (event: string) =>
    vi.fn((id: string, handler: () => void) => {
      handlers.set(`${event}:${id}`, handler);
      return Promise.resolve(() => undefined);
    });
  return {
    handlers,
    getSticky: vi.fn(),
    getStatus: vi.fn(),
    getDriveSyncStatus: vi.fn(),
    renameNote: vi.fn(),
    writeSticky: vi.fn(),
    deleteNote: vi.fn(),
    deleteEmptyNote: vi.fn(),
    noteFlushed: vi.fn(),
    closeNote: vi.fn(),
    copyText: vi.fn(),
    setNoteSeeThrough: vi.fn(),
    setNoteRolledUp: vi.fn(),
    noteRolledUp: vi.fn(),
    setNoteProjectOnly: vi.fn(),
    showVersions: vi.fn(() => Promise.resolve(null)),
    printSticky: vi.fn(() => Promise.resolve(null)),
    hangarInstalled: vi.fn(),
    hangarSessions: vi.fn(),
    sendStickyToHangar: vi.fn(),
    hangarWaiting: vi.fn(),
    noteTabs: vi.fn(),
    activateTab: vi.fn(),
    moveTab: vi.fn(),
    closeTab: vi.fn(),
    closeTabs: vi.fn(),
    detachTab: vi.fn(),
    newSticky: vi.fn(),
    windowReady: vi.fn(),
    onTabsChanged: listener("tabs"),
    onCloseRequested: listener("close"),
    onDeleteRequested: listener("delete"),
    onFlushRequested: listener("flush"),
    onChangedOutside: listener("outside"),
    onRuleCleared: listener("rule-cleared"),
    onLookChanged: vi.fn((label: string, handler: (look: { color: string }) => void) => {
      handlers.set(`look:${label}`, () => {
        handler({ color: "mint" });
      });
      return Promise.resolve(() => undefined);
    }),
  };
});

// The real error codes and their helpers (errors.ts reads them); the commands are mocked.
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  MAX_NOTE_BYTES: 1024 * 1024,
  utf8Bytes: (text: string) => new TextEncoder().encode(text).length,
  noteTabs: api.noteTabs,
  activateTab: api.activateTab,
  moveTab: api.moveTab,
  closeTab: api.closeTab,
  closeTabs: api.closeTabs,
  detachTab: api.detachTab,
  newSticky: api.newSticky,
  onTabsChanged: api.onTabsChanged,
  getSticky: api.getSticky,
  getStatus: api.getStatus,
  getDriveSyncStatus: api.getDriveSyncStatus,
  onDriveSyncChanged: vi.fn(() => Promise.resolve(() => undefined)),
  renameNote: api.renameNote,
  writeSticky: api.writeSticky,
  deleteNote: api.deleteNote,
  deleteEmptyNote: api.deleteEmptyNote,
  noteFlushed: api.noteFlushed,
  closeNote: api.closeNote,
  onCloseRequested: api.onCloseRequested,
  onDeleteRequested: api.onDeleteRequested,
  onFlushRequested: api.onFlushRequested,
  onChangedOutside: api.onChangedOutside,
  onLookChanged: api.onLookChanged,
  onRuleCleared: api.onRuleCleared,
  openHub: vi.fn(() => Promise.resolve(null)),
  setNoteColor: vi.fn(),
  setNoteOnTop: vi.fn(),
  setNoteSeeThrough: api.setNoteSeeThrough,
  setNoteRolledUp: api.setNoteRolledUp,
  noteRolledUp: api.noteRolledUp,
  setNoteProjectOnly: api.setNoteProjectOnly,
  showVersions: api.showVersions,
  printSticky: api.printSticky,
  hangarInstalled: api.hangarInstalled,
  hangarSessions: api.hangarSessions,
  sendStickyToHangar: api.sendStickyToHangar,
  hangarWaiting: api.hangarWaiting,
  onHangarSessionsChanged: vi.fn(() => Promise.resolve(() => undefined)),
  onHangarWaitingChanged: vi.fn((handler: () => void) => {
    api.handlers.set("hangar-waiting-changed", handler);
    return Promise.resolve(() => undefined);
  }),
  windowReady: api.windowReady,
  ...(await import("./dictationTestMic")).microphone,
}));

vi.mock("./clipboard", () => ({ copyText: api.copyText }));

// The real editor needs layout; a contenteditable stands in for it and reports its changes.
const editor = vi.hoisted(() => {
  const state: {
    options: EditorOptions | null;
    loads: string[];
    updates: string[];
    /** Every `setReadOnly`, in order. */
    locks: boolean[];
    created: number;
    numbers: boolean[];
    unticked: number;
    /** The pasted image on its way, as the real editor answers it. */
    pending: Promise<void> | null;
    /** What was dictated into the editor. */
    spoken: string[];
    /** The editor takes no words, as for a note that is gone. */
    refuses: boolean;
    /** What the search was asked for, and whether its bar is open. */
    found: string[];
    finding: boolean;
  } = {
    options: null,
    loads: [],
    updates: [],
    locks: [],
    created: 0,
    numbers: [],
    unticked: 0,
    pending: null,
    spoken: [],
    refuses: false,
    found: [],
    finding: false,
  };
  return state;
});

vi.mock("./chatApi", async () => (await import("./chatTesting")).waitingChat);
vi.mock("./editor", () => ({
  createNoteEditor: (parent: HTMLElement, options: EditorOptions) => {
    editor.options = options;
    editor.created += 1;
    const content = document.createElement("div");
    content.className = "cm-content";
    content.contentEditable = "true";
    content.tabIndex = 0;
    parent.append(content);
    return {
      ...chatStandIn,
      focus: () => {
        content.focus();
      },
      format: vi.fn(),
      cancelImageSize: () => false,
      closeFormatBar: () => false,
      find: (action: string) => {
        editor.found.push(action);
        editor.finding = true;
      },
      closeFind: () => {
        const open = editor.finding;
        editor.finding = false;
        return open;
      },
      load: (text: string) => {
        editor.loads.push(text);
      },
      update: (text: string) => {
        editor.updates.push(text);
      },
      toggleTask: vi.fn(),
      untickAll: () => {
        editor.unticked += 1;
        return 1;
      },
      setReadOnly: (locked: boolean) => {
        editor.locks.push(locked);
      },
      pendingImages: () => editor.pending,
      dictate: (text: string) => {
        if (editor.refuses) return false;
        editor.spoken.push(text);
        options.onChange(`Einkaufen ${text}`);
        return true;
      },
      setLineNumbers: (on: boolean) => {
        editor.numbers.push(on);
      },
      destroy: () => {
        content.remove();
      },
    };
  },
}));

const { askChat, chatStandIn } = await import("./chatTesting");
const { NoteWindow } = await import("./NoteWindow");
const { forgetDictation, heard, speak } = await import("./dictationTesting");
const STICKY_LINE_NUMBERS_KEY = "hangar-note.sticky.lineNumbers";

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;
let outside: HTMLButtonElement;

async function settle() {
  await act(async () => {
    for (let i = 0; i < 5; i++) await Promise.resolve();
  });
}

async function render(look: Look = "hangar") {
  container = document.createElement("div");
  outside = document.createElement("button");
  document.body.append(container, outside);
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <NoteWindow label={LABEL} theme="light" colorNames={{}} look={look} language="de" />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

/** The same window in another look, as the settings-changed event brings it. */
async function rerender(look: Look) {
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <NoteWindow label={LABEL} theme="light" colorNames={{}} look={look} language="de" />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

function get<T extends Element>(selector: string, type: new () => T): T {
  const element = container.querySelector(selector);
  if (!(element instanceof type)) throw new Error(`${selector} missing`);
  return element;
}

async function focus(element: HTMLElement) {
  await act(async () => {
    element.focus();
    await Promise.resolve();
  });
}

function bar(): Element | null {
  return container.querySelector("[role=toolbar]");
}

async function type(text: string) {
  await act(async () => {
    editor.options?.onChange(text);
    await Promise.resolve();
  });
}

async function request(event: "delete" | "flush" | "close" | "look" | "outside" | "tabs") {
  const handler = api.handlers.get(`${event}:${LABEL}`);
  expect(handler, event).toBeDefined();
  await act(async () => {
    handler?.();
    await Promise.resolve();
  });
  await settle();
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.getSticky.mockResolvedValue(note);
  api.getStatus.mockResolvedValue(writable);
  api.getDriveSyncStatus.mockResolvedValue({
    phase: "absent",
    synced: {},
    pending: 0,
    paused: 0,
    conflicts: 0,
  });
  api.writeSticky.mockResolvedValue("v2");
  api.renameNote.mockResolvedValue(null);
  api.deleteNote.mockResolvedValue(null);
  api.deleteEmptyNote.mockResolvedValue(true);
  api.noteFlushed.mockResolvedValue(null);
  api.closeNote.mockResolvedValue(null);
  api.copyText.mockResolvedValue(true);
  api.setNoteSeeThrough.mockImplementation((on: boolean) => Promise.resolve(on));
  api.noteRolledUp.mockResolvedValue(false);
  api.setNoteRolledUp.mockImplementation((on: boolean) =>
    Promise.resolve({ rolledUp: on, saved: true }),
  );
  api.setNoteProjectOnly.mockImplementation((on: boolean) => Promise.resolve(on));
  api.hangarInstalled.mockResolvedValue(false);
  api.hangarSessions.mockResolvedValue({ status: "ok", sessions: [] });
  api.sendStickyToHangar.mockResolvedValue({ result: "waiting" });
  api.hangarWaiting.mockResolvedValue([]);
  api.windowReady.mockResolvedValue(null);
  api.noteTabs.mockResolvedValue({ tabs: [], onTop: false });
  api.activateTab.mockResolvedValue(null);
  api.moveTab.mockResolvedValue(null);
  api.closeTab.mockResolvedValue(null);
  api.closeTabs.mockResolvedValue(null);
  api.detachTab.mockResolvedValue(null);
  api.newSticky.mockResolvedValue(null);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  outside.remove();
  api.handlers.clear();
  editor.loads = [];
  editor.updates = [];
  editor.locks = [];
  editor.created = 0;
  editor.numbers = [];
  editor.spoken = [];
  editor.refuses = false;
  forgetDictation();
  localStorage.clear();
  vi.clearAllMocks();
});

describe("note window", () => {
  it("keeps the formatting bar while the focus is anywhere in the note", async () => {
    await render();
    expect(bar()).toBeNull();
    await focus(get(".cm-content", HTMLElement));
    expect(bar()).not.toBeNull();
    // Tab from the editor into the bar: the bar stays, so it can be used by keyboard.
    await focus(get(".format-bullet", HTMLButtonElement));
    expect(bar()).not.toBeNull();
    await focus(get("[aria-haspopup=menu]", HTMLButtonElement));
    expect(bar()).not.toBeNull();
    await focus(outside);
    expect(bar()).toBeNull();
  });

  it("leaves the line numbers out of the small sticky note", async () => {
    await render();
    expect(editor.options).not.toBeNull();
    expect(editor.options?.lineNumbers).not.toBe(true);
  });

  it.each(["hangar", "paper"] as const)(
    "shows the cursor and the length in a status line at the bottom (%s)",
    async (look) => {
      await render(look);
      await act(async () => {
        editor.options?.onCursor?.({ line: 3, column: 811, selected: 12, length: 851 });
        await Promise.resolve();
      });
      const footer = get(".note > .cursor-footer", HTMLElement);
      expect(footer.textContent).toContain("Ze 3, Sp 811");
      expect(footer.textContent).toContain("(12 ausgewählt)");
      expect(footer.textContent).toContain("851 Zeichen");
      expect(footer.title).toBe("Zeile 3, Spalte 811, 12 von 851 Zeichen ausgewählt");
      expect(footer.getAttribute("aria-label")).toBe(t("footer.label"));
      // Information only: the one control is the line numbers switch, no live region.
      expect(footer.querySelector("[aria-live]")).toBeNull();
      expect(Array.from(footer.querySelectorAll("[tabindex], button"))).toEqual([
        footer.querySelector('[role="switch"]'),
      ]);
      // The last part of the note, below the formatting bar, inside the note's colors.
      expect(footer.parentElement?.lastElementChild).toBe(footer);
      expect(footer.closest<HTMLElement>(".note")?.style.getPropertyValue("--note-head")).not.toBe(
        "",
      );
    },
  );

  it("names the list shortcuts in the formatting bar", async () => {
    await render();
    await focus(get(".cm-content", HTMLElement));
    expect(get(".format-bullet", HTMLButtonElement).title).toBe("Aufzählung (Strg+Umschalt+8)");
    expect(get(".format-task", HTMLButtonElement).title).toBe("Checkliste (Strg+Umschalt+9)");
  });

  it("listens only to requests for its own window", async () => {
    await render();
    expect(api.onCloseRequested).toHaveBeenCalledWith(LABEL, expect.any(Function));
    expect(api.onDeleteRequested).toHaveBeenCalledWith(LABEL, expect.any(Function));
    expect(api.onFlushRequested).toHaveBeenCalledWith(LABEL, expect.any(Function));
    expect(api.onLookChanged).toHaveBeenCalledWith(LABEL, expect.any(Function));
  });

  it("saves first and then deletes itself when the notes area asks", async () => {
    await render();
    await type("Einkaufen und Brot");
    await request("delete");
    expect(api.writeSticky).toHaveBeenCalledWith("Einkaufen und Brot", "v1");
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, ID);
    const saved = api.writeSticky.mock.invocationCallOrder[0] ?? Infinity;
    const deleted = api.deleteNote.mock.invocationCallOrder[0] ?? -Infinity;
    expect(saved).toBeLessThan(deleted);
    expect(api.noteFlushed).not.toHaveBeenCalled();
  });

  it("keeps the note and its text when the save before a delete fails", async () => {
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    await render();
    await type("Nur hier");
    await request("delete");
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.noteFlushed).toHaveBeenCalledWith(false);
    expect(container.textContent).toContain(t("note.saveFailed"));
  });

  it("offers the text to copy when closing fails and closes on a second try within 10 s", async () => {
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await render();
    await type("Nur hier");
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    const warning = get(".note-stuck", HTMLElement);
    expect(warning.getAttribute("role")).toBe("alert");
    expect(warning.textContent).toContain(t("note.closeUnsaved"));
    const copy = Array.from(warning.querySelectorAll("button")).find(
      (element) => element.textContent === t("notes.copyMarkdown"),
    );
    if (!copy) throw new Error("copy button missing");
    await act(async () => {
      copy.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.copyText).toHaveBeenCalledWith("Nur hier");
    expect(warning.textContent).toContain(t("notes.copied"));
    // After 10 s it is a first try again; within 10 s of that it closes without the text.
    now.mockReturnValue(1_010_000);
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    now.mockReturnValue(1_019_999);
    await request("close");
    expect(api.closeNote).toHaveBeenCalledTimes(1);
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.renameNote).not.toHaveBeenCalled();
    now.mockRestore();
  });

  it("keeps the window on a second close that came before the warning was seen", async () => {
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await render();
    await type("Nur hier");
    await request("close");
    now.mockReturnValue(1_000_300);
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    now.mockRestore();
  });

  it("does not close a note over the size limit on the first try", async () => {
    await render();
    await type("x".repeat(1024 * 1024 + 1));
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    expect(container.querySelector(".note-stuck")).not.toBeNull();
  });

  it("answers a flush request before quitting with the save result", async () => {
    await render();
    await type("Letzte Zeile");
    await request("flush");
    expect(api.writeSticky).toHaveBeenCalledWith("Letzte Zeile", "v1");
    expect(api.noteFlushed).toHaveBeenCalledWith(true);

    api.writeSticky.mockRejectedValue(new Error("disk full"));
    await type("Noch eine Zeile");
    await request("flush");
    expect(api.noteFlushed).toHaveBeenLastCalledWith(false);
  });

  it("takes its title from the first line while it has a provisional one", async () => {
    api.getSticky.mockResolvedValue({ ...note, title: "Notiz 2", autoTitled: true, text: "" });
    await render();
    await type("# Einkaufsliste\n- Milch");
    await request("close");
    expect(api.renameNote).toHaveBeenCalledWith(GENERAL, ID, "Einkaufsliste", false);
    expect(api.closeNote).toHaveBeenCalled();
    expect(api.deleteNote).not.toHaveBeenCalled();
  });

  // The backend decides where it goes: without the trash while nothing was ever written into it
  // (ADR 0012), else into the trash.
  it("deletes a new note closed empty instead of keeping it", async () => {
    api.getSticky.mockResolvedValue({ ...note, title: "Notiz 2", autoTitled: true, text: "" });
    await render();
    await request("close");
    expect(api.deleteEmptyNote).toHaveBeenCalledWith(GENERAL, ID);
    expect(api.closeNote).not.toHaveBeenCalled();
  });

  /** ADR 0012, R1: after a restart the backend takes an empty new note up again as provisional. */
  it("deletes an empty new note reopened after a restart when it is closed with only spaces", async () => {
    api.getSticky.mockResolvedValue({
      ...note,
      title: "Notiz 1",
      autoTitled: true,
      onDesktop: true,
      text: "",
    });
    await render();
    await type("   ");
    await request("close");
    expect(api.deleteEmptyNote).toHaveBeenCalledWith(GENERAL, ID);
    expect(api.renameNote).not.toHaveBeenCalled();
    expect(api.closeNote).not.toHaveBeenCalled();
  });

  it("only closes a new empty note another computer wrote into meanwhile", async () => {
    api.getSticky.mockResolvedValue({ ...note, title: "Notiz 2", autoTitled: true, text: "" });
    api.deleteEmptyNote.mockResolvedValue(false);
    await render();
    await request("close");
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.closeNote).toHaveBeenCalledTimes(1);
  });

  it("keeps a note of its own title and stays read only while the notes are read only", async () => {
    api.getStatus.mockResolvedValue({
      ...writable,
      access: { state: "readOnly", reason: "otherWriter" },
    });
    await render();
    expect(container.textContent).toContain(t("note.readOnly"));
    await focus(get(".cm-content", HTMLElement));
    expect(bar()).toBeNull();
    await request("close");
    expect(api.renameNote).not.toHaveBeenCalled();
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.closeNote).toHaveBeenCalled();
  });

  it("takes a color chosen in the notes area", async () => {
    await render();
    await request("look");
    const note = get(".note", HTMLElement);
    expect(note.style.getPropertyValue("--note-bg")).not.toBe("");
    expect(note.getAttribute("style")).toContain("#dcf5e5");
  });

  it("works its menu with the keyboard and gives the focus back on Escape", async () => {
    await render();
    const button = get("[aria-haspopup=menu]", HTMLButtonElement);
    await act(async () => {
      button.click();
      await Promise.resolve();
    });
    const menu = get("[role=menu]", HTMLElement);
    const items = Array.from(
      menu.querySelectorAll('[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]'),
    );
    const focused = () => items.indexOf(document.activeElement ?? document.body);
    const press = async (key: string) => {
      await act(async () => {
        (document.activeElement ?? menu).dispatchEvent(
          new KeyboardEvent("keydown", { key, code: key, bubbles: true, cancelable: true }),
        );
        await Promise.resolve();
      });
    };
    expect(focused()).toBe(0);
    await press("ArrowDown");
    expect(focused()).toBe(1);
    await press("End");
    expect(focused()).toBe(items.length - 1);
    await press("ArrowDown");
    expect(focused()).toBe(0);
    await press("ArrowUp");
    expect(focused()).toBe(items.length - 1);
    await press("Home");
    expect(focused()).toBe(0);
    await press("Escape");
    expect(container.querySelector("[role=menu]")).toBeNull();
    expect(document.activeElement).toBe(button);
  });

  it("is always movable by its colored header, and shows its tools on hover", async () => {
    await render();
    const head = get(".note-head", HTMLElement);
    expect(head.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(head.title).toBe(t("note.drag"));
    // One region for both looks: no extra strip above the header.
    expect(container.querySelector(".note-strip")).toBeNull();
    expect(bar()).toBeNull();
    const note = get(".note", HTMLElement);
    await act(async () => {
      note.dispatchEvent(new MouseEvent("mouseover", { bubbles: true, relatedTarget: outside }));
      await Promise.resolve();
    });
    expect(bar()).not.toBeNull();
    // The bar's place is kept while it is hidden, so the text never jumps.
    expect(container.querySelector(".format-slot")).not.toBeNull();
  });

  it("says why a save failed in a plain sentence", async () => {
    api.writeSticky.mockRejectedValue("disk-full");
    await render();
    await type("Nur hier");
    await request("flush");
    expect(container.textContent).toContain(t("storage.diskFull"));
    expect(container.textContent).not.toContain("disk-full");
  });

  it("says why an image was not pasted until you type on", async () => {
    await render();
    act(() => {
      editor.options?.images?.onFailed("image-too-large");
    });
    expect(container.querySelector(".note-message[role=status]")?.textContent).toBe(
      t("image.tooLarge"),
    );
    await type("weiter");
    expect(container.textContent).not.toContain(t("image.tooLarge"));
  });
});

describe("note window and a pasted image", () => {
  afterEach(() => {
    editor.pending = null;
  });

  it("says that an image was not pasted", async () => {
    await render();
    act(() => {
      editor.options?.images?.onDropped();
    });
    expect(container.querySelector(".note-message[role=status]")?.textContent).toBe(
      t("image.dropped"),
    );
  });

  it("waits for an image on its way into a note with text before it closes", async () => {
    await render();
    let stored: () => void = () => undefined;
    editor.pending = new Promise<void>((resolve) => {
      stored = resolve;
    });
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    await act(async () => {
      stored();
      await Promise.resolve();
    });
    await settle();
    expect(api.closeNote).toHaveBeenCalledOnce();
  });

  it("does not drop a new note as empty while an image is on its way into it", async () => {
    api.getSticky.mockResolvedValue({ ...note, text: "", autoTitled: true });
    await render();
    let stored: () => void = () => undefined;
    editor.pending = new Promise<void>((resolve) => {
      stored = resolve;
    });
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    await act(async () => {
      editor.options?.onChange(`![](assets/${"a".repeat(64)}.png)`);
      stored();
      await Promise.resolve();
    });
    await settle();
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.writeSticky).toHaveBeenCalled();
    expect(api.closeNote).toHaveBeenCalled();
  });
});

const STICKY_LOOKS: readonly Look[] = ["hangar", "paper"];

describe.each(STICKY_LOOKS)("note window in the look %s", (look) => {
  it("can always be moved by its header, which is always there", async () => {
    await render(look);
    const region = container.querySelector(".note-head");
    expect(region?.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(region?.getAttribute("title")).toBe(t("note.drag"));
    expect(get(".note", HTMLElement).dataset["look"]).toBe(look);
  });

  it("shows the formatting bar while you write", async () => {
    await render(look);
    expect(bar()).toBeNull();
    await focus(get(".cm-content", HTMLElement));
    expect(bar()).not.toBeNull();
    expect(container.querySelector(".format-slot")).not.toBeNull();
  });

  it("saves before closing and closes an unsaved note only on the second try", async () => {
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    const now = vi.spyOn(Date, "now").mockReturnValue(7_000_000);
    await render(look);
    await type("Nur hier");
    await request("close");
    expect(api.writeSticky).toHaveBeenCalledWith("Nur hier", "v1");
    expect(api.closeNote).not.toHaveBeenCalled();
    expect(get(".note-stuck", HTMLElement).getAttribute("role")).toBe("alert");
    now.mockReturnValue(7_005_000);
    await request("close");
    expect(api.closeNote).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });
});

describe("note window: looks", () => {
  it("names the note and its progress in the hangar look, and says whether it is saved", async () => {
    api.getSticky.mockResolvedValue({ ...note, text: "Einkaufen\n- [x] Milch\n- [ ] Brot" });
    await render("hangar");
    expect(get(".note-head-title", HTMLElement).textContent).toBe("Einkaufen");
    expect(get(".note-head-progress", HTMLElement).textContent).toContain("1/2");
    await focus(get(".cm-content", HTMLElement));
    expect(get(".format-saved", HTMLElement).textContent).toBe(t("notes.saved"));
  });

  it("keeps its editor and what waits to be saved when the look changes", async () => {
    await render();
    const content = get(".cm-content", HTMLElement);
    await type("Noch nicht gespeichert");
    expect(api.writeSticky).not.toHaveBeenCalled();
    await rerender("paper");
    expect(get(".cm-content", HTMLElement)).toBe(content);
    expect(container.querySelector(".note-strip")).toBeNull();
    await rerender("hangar");
    expect(get(".cm-content", HTMLElement)).toBe(content);
    await request("flush");
    expect(api.writeSticky).toHaveBeenCalledWith("Noch nicht gespeichert", "v1");
    expect(api.noteFlushed).toHaveBeenCalledWith(true);
  });
});

function buttonNamed(text: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll("button")).find(
    (element) => element.textContent === text,
  );
  if (!found) throw new Error(`button ${text} missing`);
  return found;
}

async function press(element: HTMLElement) {
  await act(async () => {
    element.click();
    await Promise.resolve();
  });
  await settle();
}

describe("note window: text appended outside while typing (ADR 0068)", () => {
  async function onDisk() {
    api.getSticky.mockResolvedValue(note);
    await render();
    const disk = slowDisk(note.text, note.version);
    api.getSticky.mockImplementation(async () => ({ ...note, ...(await disk.read()) }));
    api.writeSticky.mockImplementation(disk.write);
    let updates = editor.updates.length;
    let screen = note.text;
    const shown = () => {
      if (editor.updates.length > updates) {
        updates = editor.updates.length;
        screen = editor.updates.at(-1) ?? screen;
      }
      return screen;
    };
    const typed = async (change: (text: string) => string) => {
      screen = change(shown());
      await type(screen);
    };
    const step = async (fail = false) => {
      const next = disk.next();
      if (next === null) return false;
      await act(async () => {
        next(fail);
        await Promise.resolve();
      });
      await settle();
      return true;
    };
    const drain = async () => {
      for (let round = 0; round < 4; round++) {
        await request("flush");
        while (await step());
      }
    };
    return { disk, shown, typed, step, drain };
  }

  it("keeps what is typed while the append is being read", async () => {
    const { disk, typed, step, drain } = await onDisk();
    disk.append("clip");
    await typed((text) => `${text} eins`);
    await request("flush");
    await step(); // the write is refused
    await typed((text) => `${text} zwei`);
    await drain();
    expect(disk.text()).toBe("Einkaufen eins zwei\n\nclip\n");
  });

  it("appends once when the write after the merge fails", async () => {
    const { disk, typed, step, drain } = await onDisk();
    disk.append("clip");
    await typed((text) => `${text} eins`);
    await request("flush");
    await step(); // refused
    await step(); // read
    await step(true); // the merged write fails
    await drain();
    expect(disk.text()).toBe("Einkaufen eins\n\nclip\n");
  });

  it("takes a second append that falls between the read and the write", async () => {
    const { disk, typed, step, drain } = await onDisk();
    disk.append("clip");
    await typed((text) => `${text} eins`);
    await request("flush");
    await step();
    await step();
    disk.append("more");
    await drain();
    expect(disk.text()).toBe("Einkaufen eins\n\nclip\n\nmore\n");
    expect(container.querySelector(".note-stuck")).toBeNull();
  });

  it("has every typed and appended text on disk exactly once, in any order", async () => {
    for (let seed = 1; seed <= 150; seed++) {
      const random = seeded(seed);
      const { disk, shown, typed, step, drain } = await onDisk();
      const written: string[] = [];
      let appends = 0;
      for (let move = 0; move < 40; move++) {
        const what = random(10);
        if (what < 3) {
          const token = `t${String(move)}`;
          written.push(token);
          const lines = shown().split("\n");
          const at = random(lines.length);
          await typed(() =>
            lines.map((line, index) => (index === at ? `${line} ${token}` : line)).join("\n"),
          );
        } else if (what === 3 && appends < 3) {
          appends += 1;
          written.push(`a${String(move)}`);
          disk.append(`a${String(move)}`);
        } else if (what === 4) {
          await request("flush");
        } else if (what === 5) {
          await request("outside");
        } else {
          await step(random(6) === 0);
        }
      }
      await drain();
      await request("outside");
      await drain();
      for (const token of written) {
        expect(timesIn(disk.text(), token), `seed ${String(seed)}: ${token}`).toBe(1);
      }
      act(() => {
        root.unmount();
      });
      container.remove();
    }
  }, 60_000);
});

describe("note window: changed outside", () => {
  it("saves with the version it was read with and then with the one each save answers", async () => {
    await render();
    await type("Eins");
    await request("flush");
    await type("Zwei");
    await request("flush");
    expect(api.writeSticky.mock.calls).toEqual([
      ["Eins", "v1"],
      ["Zwei", "v2"],
    ]);
  });

  it("keeps the typed text and one appended outside without asking (ADR 0068)", async () => {
    api.writeSticky.mockRejectedValueOnce("changed").mockResolvedValue("v9");
    await render();
    api.getSticky.mockResolvedValue({ ...note, text: `${note.text}\n\nclip\n`, version: "v7" });
    await type("Meine Fassung");
    await request("flush");
    expect(api.writeSticky).toHaveBeenLastCalledWith("Meine Fassung\n\nclip\n", "v7");
    expect(container.querySelector(".note-stuck")).toBeNull();
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
  });

  it("keeps the text, offers reload and copy, and reloads only after asking", async () => {
    api.writeSticky.mockRejectedValue("changed");
    await render();
    await type("Meine Fassung");
    await request("flush");
    expect(api.noteFlushed).toHaveBeenCalledWith(false);
    const alert = get(".note-stuck", HTMLElement);
    expect(alert.getAttribute("role")).toBe("alert");
    expect(alert.textContent).toContain(t("error.changed"));
    expect(container.textContent).not.toContain("changed");
    await press(buttonNamed(t("notes.copyMarkdown")));
    expect(api.copyText).toHaveBeenCalledWith("Meine Fassung");
    // Further saves are not sent: each would be refused the same way.
    await type("Meine Fassung, mehr");
    await request("flush");
    expect(api.writeSticky).toHaveBeenCalledTimes(1);
    // "Reload" asks first; going back keeps everything.
    await press(buttonNamed(t("notes.reloadNote")));
    // The start, and the look whether the file was only appended to (ADR 0068).
    expect(api.getSticky).toHaveBeenCalledTimes(2);
    expect(container.textContent).toContain(t("notes.reloadDiscards"));
    await press(buttonNamed(t("notes.reloadCancel")));
    expect(container.textContent).toContain(t("error.changed"));
    // The start, and the look whether the file was only appended to (ADR 0068).
    expect(api.getSticky).toHaveBeenCalledTimes(2);
    // Confirmed: the note as it is now, and saving goes on with its version.
    api.getSticky.mockResolvedValue({ ...note, text: "Von außen", version: "v7" });
    api.writeSticky.mockResolvedValue("v8");
    await press(buttonNamed(t("notes.reloadNote")));
    await press(buttonNamed(t("notes.reloadConfirm")));
    expect(api.getSticky).toHaveBeenCalledTimes(3);
    expect(container.querySelector(".note-stuck")).toBeNull();
    await request("flush");
    expect(api.writeSticky).toHaveBeenCalledTimes(1);
    await type("Von außen, weiter");
    await request("flush");
    expect(api.writeSticky).toHaveBeenLastCalledWith("Von außen, weiter", "v7");
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
  });

  it("closes a note changed outside only on the second try, as after any failed save", async () => {
    api.writeSticky.mockRejectedValue("changed");
    const now = vi.spyOn(Date, "now").mockReturnValue(9_000_000);
    await render();
    await type("Meine Fassung");
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("note.closeUnsaved"));
    now.mockReturnValue(9_004_000);
    await request("close");
    expect(api.closeNote).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });
});

describe("note window: a change outside without a click", () => {
  it("shows the note as its file is now while nothing waits for its save", async () => {
    await render();
    api.getSticky.mockResolvedValue({ ...note, text: "Von Hangar", version: "v9" });
    await request("outside");
    // In place (cursor and scroll stay), not as another note.
    expect(editor.updates).toEqual(["Von Hangar"]);
    expect(editor.loads).toEqual([]);
    await type("Von Hangar, weiter");
    await request("flush");
    expect(api.writeSticky).toHaveBeenLastCalledWith("Von Hangar, weiter", "v9");
  });

  it("keeps typed text that waits for its save; that save then asks first", async () => {
    await render();
    await type("Meins");
    api.getSticky.mockResolvedValue({ ...note, text: "Von Hangar", version: "v9" });
    await request("outside");
    expect(editor.updates).toEqual([]);
  });

  it("keeps a text over the limit, which was never sent and exists only here", async () => {
    await render();
    await type("x".repeat(1024 * 1024 + 1));
    api.getSticky.mockResolvedValue({ ...note, text: "Von Hangar", version: "v9" });
    await request("outside");
    expect(editor.updates).toEqual([]);
  });

  it("ignores its own save (the version did not change)", async () => {
    await render();
    await request("outside");
    expect(editor.updates).toEqual([]);
  });

  it("says plainly that the note was deleted outside and keeps its text to copy", async () => {
    await render();
    await type("Nur hier");
    api.getSticky.mockRejectedValue("not-found");
    await request("outside");
    const notice = get(".note-stuck", HTMLElement);
    expect(notice.getAttribute("role")).toBe("status");
    expect(notice.textContent).toContain(t("note.deletedOutside"));
    await press(buttonNamed(t("notes.copyMarkdown")));
    expect(api.copyText).toHaveBeenCalledWith("Nur hier");
    expect(editor.loads).toEqual([]);
  });
});

describe("sticky note: synced through Hangar Drive", () => {
  it("says so in its status line when Hangar Drive keeps it on your server", async () => {
    api.getDriveSyncStatus.mockResolvedValue({
      phase: "active",
      synced: { general: [ID] },
      pending: 0,
      paused: 0,
      conflicts: 0,
    });
    await render();
    const mark = container.querySelector(".cursor-footer .cursor-synced");
    expect(mark?.textContent).toBe(t("drive.synced"));
    expect(mark?.getAttribute("title")).toBe(t("drive.synced"));
  });

  it("says nothing for a note Hangar Drive does not keep", async () => {
    api.getDriveSyncStatus.mockResolvedValue({
      phase: "active",
      synced: { general: ["other"] },
      pending: 1,
      paused: 0,
      conflicts: 0,
    });
    await render();
    expect(container.querySelector(".cursor-footer")).not.toBeNull();
    expect(container.querySelector(".cursor-synced")).toBeNull();
  });

  it.each(["hangar", "paper"] as const)(
    "shows Hangar Drive's small sign in its header in %s, before the menu",
    async (look) => {
      api.getDriveSyncStatus.mockResolvedValue({
        phase: "active",
        synced: { general: ["other"] },
        pending: 1,
        paused: 0,
        conflicts: 0,
      });
      await render(look);
      const sign = container.querySelector<HTMLButtonElement>(".note-head .drive-sign");
      expect(sign?.classList.contains("compact")).toBe(true);
      expect(sign?.dataset.sign).toBe("syncing");
      expect(sign?.getAttribute("aria-label")).toBe(t("drive.signSyncing"));
      expect(
        sign?.closest(".drive-sign-wrap")?.nextElementSibling?.getAttribute("aria-label"),
      ).toBe(t("note.menu"));
      const bubble = document.getElementById(sign?.getAttribute("aria-describedby") ?? "");
      expect(bubble?.textContent).toBe("Wird gesichert: 1 Notiz");
    },
  );

  it("shows no sign in its header without Hangar Drive", async () => {
    await render();
    expect(container.querySelector(".note-head")).not.toBeNull();
    expect(container.querySelector(".drive-sign")).toBeNull();
  });
});

describe("sticky note: the line numbers switch", () => {
  function numbersSwitch(): HTMLButtonElement {
    const found = container.querySelector<HTMLButtonElement>('.cursor-footer [role="switch"]');
    if (!found) throw new Error("line numbers switch missing");
    return found;
  }

  it("starts off, named, as a button the keys can reach", async () => {
    await render();
    const toggle = numbersSwitch();
    expect(toggle.type).toBe("button");
    expect(toggle.getAttribute("aria-checked")).toBe("false");
    expect(toggle.getAttribute("aria-label")).toBe(t("footer.lineNumbers"));
    expect(toggle.title).toBe(t("footer.lineNumbers"));
    expect(editor.options?.lineNumbers).toBe(false);
  });

  it("turns them on in the same editor and keeps the choice for every sticky note", async () => {
    await render();
    await act(async () => {
      numbersSwitch().click();
      await Promise.resolve();
    });
    expect(numbersSwitch().getAttribute("aria-checked")).toBe("true");
    expect(editor.numbers.at(-1)).toBe(true);
    // Reconfigured in place: no second editor, so cursor, selection and history stay.
    expect(editor.created).toBe(1);
    expect(localStorage.getItem(STICKY_LINE_NUMBERS_KEY)).toBe("1");
    await act(async () => {
      numbersSwitch().click();
      await Promise.resolve();
    });
    expect(editor.numbers.at(-1)).toBe(false);
    expect(localStorage.getItem(STICKY_LINE_NUMBERS_KEY)).toBe("0");
  });

  it("starts with the stored choice", async () => {
    localStorage.setItem(STICKY_LINE_NUMBERS_KEY, "1");
    await render();
    expect(editor.options?.lineNumbers).toBe(true);
    expect(numbersSwitch().getAttribute("aria-checked")).toBe("true");
  });

  it("follows a change in another sticky note", async () => {
    await render();
    await act(async () => {
      localStorage.setItem(STICKY_LINE_NUMBERS_KEY, "1");
      window.dispatchEvent(new StorageEvent("storage", { key: STICKY_LINE_NUMBERS_KEY }));
      await Promise.resolve();
    });
    expect(numbersSwitch().getAttribute("aria-checked")).toBe("true");
    expect(editor.numbers.at(-1)).toBe(true);
    expect(editor.created).toBe(1);
  });
});

describe("sticky note: see-through when not in use (ADR 0018)", () => {
  const shown = () => get(".note", HTMLElement);
  const windowEvent = async (name: "focus" | "blur") => {
    await act(async () => {
      window.dispatchEvent(new Event(name));
      await Promise.resolve();
    });
  };
  const pointer = async (name: "mouseover" | "mouseout") => {
    await act(async () => {
      shown().dispatchEvent(new MouseEvent(name, { bubbles: true, relatedTarget: outside }));
      await Promise.resolve();
    });
  };
  const openMenu = async () => {
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
  };
  const seeThroughItem = () => {
    const found = Array.from(
      container.querySelectorAll<HTMLButtonElement>('[role="menuitemcheckbox"]'),
    ).find((item) => item.textContent === t("note.seeThrough"));
    if (!found) throw new Error("see-through item missing");
    return found;
  };

  it("fades only while the pointer is elsewhere and the window has no focus", async () => {
    api.getSticky.mockResolvedValue({ ...note, seeThrough: true });
    await render();
    await windowEvent("blur");
    expect(shown().classList.contains("faded")).toBe(true);
    expect(shown().style.getPropertyValue("--note-faded-opacity")).toBe("0.6");
    await pointer("mouseover");
    expect(shown().classList.contains("faded")).toBe(false);
    await pointer("mouseout");
    expect(shown().classList.contains("faded")).toBe(true);
    await windowEvent("focus");
    expect(shown().classList.contains("faded")).toBe(false);
  });

  it("never fades a note without the setting", async () => {
    await render();
    await windowEvent("blur");
    expect(shown().classList.contains("faded")).toBe(false);
  });

  it("is switched in the note's menu and keeps what the backend stored", async () => {
    await render();
    await openMenu();
    const item = seeThroughItem();
    expect(item.getAttribute("aria-checked")).toBe("false");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.setNoteSeeThrough).toHaveBeenCalledWith(true);
    expect(seeThroughItem().getAttribute("aria-checked")).toBe("true");
    // With the menu open the note stays solid, even without focus or pointer.
    await windowEvent("blur");
    expect(shown().classList.contains("faded")).toBe(false);
  });
});

describe("sticky note: calm at rest (ADR 0064)", () => {
  const calm = () => get(".note", HTMLElement).classList.contains("calm");
  const pointer = (name: "mouseenter" | "mouseleave") => {
    act(() => {
      document.documentElement.dispatchEvent(new MouseEvent(name));
    });
  };

  it("keeps every button in its place with its name, in sight only under the pointer", async () => {
    await render();
    const names = () =>
      Array.from(container.querySelectorAll(".note-head button"), (each) =>
        each.getAttribute("aria-label"),
      );
    const atRest = names();
    expect(calm()).toBe(true);
    expect(atRest).toContain(t("note.close"));
    pointer("mouseenter");
    expect(calm()).toBe(false);
    expect(names()).toEqual(atRest);
  });

  it("says that text is not saved for as long as it is not, also under the pointer", async () => {
    await render();
    api.writeSticky.mockReturnValue(new Promise(() => undefined));
    vi.useFakeTimers();
    try {
      await type("Neuer Text");
      act(() => {
        vi.advanceTimersByTime(3000);
      });
      const mark = () => container.querySelector(".note-head [role=status]")?.textContent;
      expect(mark()).toBe(t("notes.unsaved"));
      pointer("mouseenter");
      expect(calm()).toBe(false);
      expect(mark()).toBe(t("notes.unsaved"));
    } finally {
      vi.useRealTimers();
    }
  });

  it("stays awake while its menu is open", async () => {
    await render();
    pointer("mouseenter");
    act(() => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
    });
    pointer("mouseleave");
    expect(container.querySelector(".note-menu")).not.toBeNull();
    expect(calm()).toBe(false);
  });
});

describe("sticky note: rolled up to its title bar (ADR 0034)", () => {
  const shown = () => get(".note", HTMLElement);
  /** The second press of a double click on a part of the header. */
  const press = async (target: Element, detail = 2, button = 0) => {
    await act(async () => {
      target.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, detail, button }));
      await Promise.resolve();
    });
    await settle();
  };
  const headerFill = () => get(".note-head [data-tauri-drag-region]:not(.note-head)", HTMLElement);

  it("rolls up and out again with a double click on the header", async () => {
    await render();
    expect(shown().classList.contains("rolled")).toBe(false);
    await press(headerFill());
    expect(api.setNoteRolledUp).toHaveBeenLastCalledWith(true);
    expect(shown().classList.contains("rolled")).toBe(true);
    await press(get(".note-head", HTMLElement));
    expect(api.setNoteRolledUp).toHaveBeenLastCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
    expect(editor.created).toBe(1);
  });

  it("ignores a single click, another button and a double click on the header's buttons", async () => {
    await render();
    await press(headerFill(), 1);
    await press(headerFill(), 2, 2);
    await press(get("[aria-haspopup=menu]", HTMLButtonElement));
    await press(get(`button[aria-label="${t("note.close")}"]`, HTMLButtonElement));
    expect(api.setNoteRolledUp).not.toHaveBeenCalled();
  });

  it("saves what is typed before it rolls up, and stays open when that fails", async () => {
    await render();
    await type("Neuer Text");
    await press(headerFill());
    expect(api.writeSticky).toHaveBeenCalledWith("Neuer Text", "v1");
    expect(shown().classList.contains("rolled")).toBe(true);

    await press(headerFill());
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    await type("Noch mehr");
    api.setNoteRolledUp.mockClear();
    await press(headerFill());
    expect(api.setNoteRolledUp).not.toHaveBeenCalled();
    expect(shown().classList.contains("rolled")).toBe(false);
    expect(container.textContent).toContain(t("notes.unsaved"));
  });

  it("is reachable by keyboard: a menu item rolls up, a button of the header rolls out", async () => {
    await render();
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
    const item = Array.from(
      container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
    ).find((each) => each.textContent === t("note.rollUp"));
    if (!item) throw new Error("roll up item missing");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    await settle();
    expect(shown().classList.contains("rolled")).toBe(true);
    // The menu has no room in a rolled-up window: the header has a button of its own.
    expect(container.querySelector("[aria-haspopup=menu]")).toBeNull();
    const out = get(`button[aria-label="${t("note.rollOut")}"]`, HTMLButtonElement);
    expect(document.activeElement).toBe(out);
    await act(async () => {
      out.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.setNoteRolledUp).toHaveBeenLastCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("starts rolled up when the note was, without taking the focus", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    await render();
    expect(shown().classList.contains("rolled")).toBe(true);
    expect(container.querySelector(".note-head-title")?.textContent).toBe("Einkaufen");
    expect(document.activeElement).not.toBe(container.querySelector(".note-head button"));
    expect(api.setNoteRolledUp).not.toHaveBeenCalled();
  });

  it("shows the title in a rolled-up paper note, which has none otherwise", async () => {
    await render("paper");
    expect(container.querySelector(".note-head-title")).toBeNull();
    await press(get(".note-head", HTMLElement));
    expect(container.querySelector(".note-head-title")?.textContent).toBe("Einkaufen");
  });

  it("rolls out by itself when the note could not be read, also from a rolled-up start", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    api.getSticky.mockRejectedValue(new Error("broken"));
    await render();
    expect(api.setNoteRolledUp).toHaveBeenCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
    expect(container.textContent).toContain(t("note.loadFailed"));
  });

  it("can be rolled up and out again although the note could not be read", async () => {
    api.getSticky.mockRejectedValue(new Error("broken"));
    await render();
    await press(headerFill());
    expect(api.setNoteRolledUp).toHaveBeenNthCalledWith(1, true);
    // The line would be hidden, so it rolls out by itself again.
    expect(api.setNoteRolledUp).toHaveBeenNthCalledWith(2, false);
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("keeps the window's roll state when the note is read again after a failed store", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    api.setNoteRolledUp.mockResolvedValue({ rolledUp: false, saved: false });
    await render();
    await press(get(".note-head", HTMLElement));
    expect(shown().classList.contains("rolled")).toBe(false);
    // The read note claims "rolled up": the window keeps the state of its own.
    api.getSticky.mockResolvedValue({ ...note, version: "v9", text: "Neu", rolledUp: true });
    await request("outside");
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("does not change the roll state when a menu setting changes the note", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    // Every note the menu's change reads back claims "rolled up"; the window keeps its own state.
    api.getSticky.mockResolvedValue({ ...note, rolledUp: true });
    api.setNoteRolledUp.mockResolvedValue({ rolledUp: false, saved: false });
    await render();
    await press(get(".note-head", HTMLElement));
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
    const item = Array.from(
      container.querySelectorAll<HTMLButtonElement>('[role="menuitemcheckbox"]'),
    ).find((each) => each.textContent === t("note.seeThrough"));
    if (!item) throw new Error("item missing");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    await settle();
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("stays rolled up when the note is only read-only, as nothing is lost by hiding its line", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    api.getStatus.mockResolvedValue({
      access: { state: "readOnly", reason: "otherWriter" },
      rootKind: "development",
      project: null,
    });
    await render();
    expect(shown().classList.contains("rolled")).toBe(true);
    expect(api.setNoteRolledUp).not.toHaveBeenCalled();
  });

  it("tells when the backend refused and keeps the note as it was", async () => {
    api.setNoteRolledUp.mockRejectedValue("denied");
    await render();
    await press(headerFill());
    expect(shown().classList.contains("rolled")).toBe(false);
    expect(container.textContent).toContain(t("note.rollFailed"));
  });

  it("tells when it rolled out but could not store that", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    api.setNoteRolledUp.mockResolvedValue({ rolledUp: false, saved: false });
    await render();
    await press(get(".note-head", HTMLElement));
    expect(shown().classList.contains("rolled")).toBe(false);
    expect(container.textContent).toContain(t("note.rollNotSaved"));
  });

  it("rolls out by itself when a failed save would otherwise stay hidden", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    await render();
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    await type("Text");
    await act(async () => {
      await request("flush");
    });
    await settle();
    expect(api.setNoteRolledUp).toHaveBeenCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("rolls out by itself when the file was changed outside and a save is refused", async () => {
    api.noteRolledUp.mockResolvedValue(true);
    await render();
    api.writeSticky.mockRejectedValue("changed");
    await type("Eigener Text");
    await act(async () => {
      await request("flush");
    });
    await settle();
    expect(api.setNoteRolledUp).toHaveBeenCalledWith(false);
  });
});

describe("sticky note: only with the active project (ADR 0028)", () => {
  const projectNote: OpenedNote = {
    ...note,
    folderKey: "0123456789abcdef0123456789abcdef",
    path: "C:\\work\\atlas",
  };
  const openMenu = async () => {
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
  };
  const projectOnlyItem = () =>
    Array.from(container.querySelectorAll<HTMLButtonElement>('[role="menuitemcheckbox"]')).find(
      (item) => item.textContent === t("note.projectOnly"),
    ) ?? null;

  it("is offered for a project's note while Hangar is installed and keeps what was stored", async () => {
    api.getSticky.mockResolvedValue(projectNote);
    api.hangarInstalled.mockResolvedValue(true);
    await render();
    await openMenu();
    const item = projectOnlyItem();
    expect(item?.getAttribute("aria-checked")).toBe("false");
    expect(item?.title).toBe(t("note.projectOnlyHint"));
    await act(async () => {
      item?.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.setNoteProjectOnly).toHaveBeenCalledWith(true);
    expect(projectOnlyItem()?.getAttribute("aria-checked")).toBe("true");
  });

  it("shows the stored state, also without Hangar, and switches it off", async () => {
    api.getSticky.mockResolvedValue({ ...projectNote, projectOnly: true });
    api.setNoteProjectOnly.mockResolvedValue(false);
    await render();
    await openMenu();
    expect(projectOnlyItem()?.getAttribute("aria-checked")).toBe("true");
    await act(async () => {
      projectOnlyItem()?.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.setNoteProjectOnly).toHaveBeenCalledWith(false);
    // Off and without Hangar, there is nothing left to offer.
    expect(projectOnlyItem()).toBeNull();
  });

  it("is not offered without Hangar, unless it is on already", async () => {
    api.getSticky.mockResolvedValue(projectNote);
    await render();
    await openMenu();
    expect(projectOnlyItem()).toBeNull();
  });

  it("is never offered for a private note", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    await render();
    await openMenu();
    expect(projectOnlyItem()).toBeNull();
    expect(api.setNoteProjectOnly).not.toHaveBeenCalled();
  });
});

describe("sticky note: pinned to a program (ADR 0052)", () => {
  it("shows keep on top as given while pinned", async () => {
    api.getSticky.mockResolvedValue({ ...note, onlyProgram: "excel.exe" });
    await render();
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
    const item = Array.from(
      container.querySelectorAll<HTMLButtonElement>('[role="menuitemcheckbox"]'),
    ).find((each) => each.textContent === t("note.keepOnTop"));
    expect(item?.disabled).toBe(true);
    expect(item?.getAttribute("aria-checked")).toBe("true");
    // "Always show" from the notes area: the box is the person's own choice again.
    await act(async () => {
      api.handlers.get(`rule-cleared:${LABEL}`)?.();
      await Promise.resolve();
    });
    expect(item?.disabled).toBe(false);
    expect(item?.getAttribute("aria-checked")).toBe("false");
  });
});

describe("sticky note: earlier versions (ADR 0019)", () => {
  it("saves first, then asks the notes area to show the note's versions", async () => {
    await render();
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
    const item = Array.from(
      container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
    ).find((each) => each.textContent === t("versions.open"));
    if (!item) throw new Error("versions item missing");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.showVersions).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".note-menu")).toBeNull();
  });
});

describe("sticky note: printing (ADR 0037)", () => {
  const PLATFORM = currentPlatform();
  const openMenu = async () => {
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
  };
  const printItem = () =>
    Array.from(container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')).find(
      (each) => each.textContent === t("notes.print"),
    );

  it("saves first, then asks the notes area to print the note", async () => {
    await render();
    await type("Einkaufen\nMilch");
    api.writeSticky.mockClear();
    await openMenu();
    const item = printItem();
    if (!item) throw new Error("print item missing");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.writeSticky).toHaveBeenCalledTimes(1);
    expect(api.printSticky).toHaveBeenCalledTimes(1);
    expect(container.querySelector(".note-menu")).toBeNull();
  });

  it("prints with Ctrl+P and keeps the WebView's own print away", async () => {
    await render();
    const event = new KeyboardEvent("keydown", {
      key: "p",
      code: "KeyP",
      ctrlKey: PLATFORM !== "mac",
      metaKey: PLATFORM === "mac",
      bubbles: true,
      cancelable: true,
    });
    await act(async () => {
      window.dispatchEvent(event);
      await Promise.resolve();
    });
    await settle();
    expect(event.defaultPrevented).toBe(true);
    expect(api.printSticky).toHaveBeenCalledTimes(1);
  });

  it("does not print a note that could not be saved", async () => {
    await render();
    api.writeSticky.mockRejectedValue(new Error("disk full"));
    await type("Einkaufen\nMilch");
    await openMenu();
    const item = printItem();
    if (!item) throw new Error("print item missing");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.printSticky).not.toHaveBeenCalled();
  });
});

describe("sticky note: search in the note", () => {
  const press = async (target: Element, key: string, more: KeyboardEventInit = {}) => {
    const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...more });
    await act(async () => {
      target.dispatchEvent(event);
      await Promise.resolve();
    });
    return event;
  };
  const command = currentPlatform() === "mac" ? { metaKey: true } : { ctrlKey: true };

  it("opens with its key and closes with Escape before the text is left", async () => {
    editor.found = [];
    await render();
    const content = get(".cm-content", HTMLElement);
    content.focus();
    expect((await press(content, "f", command)).defaultPrevented).toBe(true);
    await press(content, "F3");
    await press(content, "F3", { shiftKey: true });
    expect(editor.found).toEqual(["find", "next", "previous"]);
    await press(content, "Escape");
    expect(editor.finding).toBe(false);
    expect(document.activeElement).toBe(content);
    await press(content, "Escape");
    expect(document.activeElement).not.toBe(content);
  });

  it("leaves an Escape that ends a composition alone", async () => {
    await render();
    const content = get(".cm-content", HTMLElement);
    await press(content, "f", command);
    content.focus();
    // WebKit tells the end of the composition before the key that ended it.
    for (const init of [{ isComposing: true }, ENDED_BEFORE]) {
      expect((await press(content, "Escape", init)).defaultPrevented).toBe(false);
    }
    expect(editor.finding).toBe(true);
    expect(document.activeElement).toBe(content);
    await press(content, "Escape");
    expect(editor.finding).toBe(false);
  });

  it("opens from the field of the AI chat, whose Escape closes the chat alone", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    editor.found = [];
    await render();
    await act(async () => {
      get(`button[aria-label="${t("chat.title")}"]`, HTMLButtonElement).click();
      await Promise.resolve();
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 10));
    });
    const field = get(".chat-input", HTMLTextAreaElement);
    field.focus();
    expect((await press(field, "f", command)).defaultPrevented).toBe(true);
    expect(editor.found).toEqual(["find"]);
    await press(field, "Escape");
    expect(container.querySelector(".chat-input")).toBeNull();
    expect(editor.finding).toBe(true);
  });

  it("is in the note's menu", async () => {
    editor.found = [];
    await render();
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
    const item = get('[data-menu-key="find"]', HTMLButtonElement);
    expect(item.textContent).toContain(t("find.menu"));
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    expect(editor.found).toEqual(["find"]);
    expect(container.querySelector(".note-menu")).toBeNull();
  });
});

describe("sticky note: send to Hangar", () => {
  const session = {
    id: 7,
    title: "Fix the login",
    program: "claude",
    folderName: "atlas-web",
    state: "idle",
    active: true,
  };

  function menuItems(): HTMLButtonElement[] {
    return Array.from(container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'));
  }

  async function openMenu() {
    await act(async () => {
      get("[aria-haspopup=menu]", HTMLButtonElement).click();
      await Promise.resolve();
    });
    await settle();
  }

  async function press(element: HTMLElement) {
    await act(async () => {
      element.click();
      await Promise.resolve();
    });
    await settle();
  }

  function waitingLine(): string | null {
    return container.querySelector(".note-waiting")?.textContent ?? null;
  }

  it("offers the item only while Hangar is installed", async () => {
    await render();
    await openMenu();
    expect(menuItems().some((each) => each.textContent === t("hangar.send"))).toBe(false);
  });

  it("saves first, sends to the session clicked and then says it waits in Hangar", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    api.hangarSessions.mockResolvedValue({ status: "ok", sessions: [session] });
    await render();
    await type("Einkaufen\nBrot");
    await openMenu();
    const item = menuItems().find((each) => each.textContent === t("hangar.send"));
    if (!item) throw new Error("send item missing");
    await press(item);
    expect(api.writeSticky).toHaveBeenCalledWith("Einkaufen\nBrot", "v1");
    const row = container.querySelector<HTMLButtonElement>(".to-hangar-session");
    if (!row) throw new Error("session missing");
    expect(row.textContent).toContain(t("hangar.state.idle"));
    await press(row);
    expect(api.sendStickyToHangar).toHaveBeenCalledWith(7);
    expect(container.querySelector(".to-hangar-dialog")).toBeNull();
    expect(waitingLine()).toBe(t("hangar.waiting"));
    // Hangar used the card.
    await act(async () => {
      api.handlers.get("hangar-waiting-changed")?.();
      await Promise.resolve();
    });
    await settle();
    expect(waitingLine()).toBeNull();
  });

  it("keeps Escape for the dialog: it closes the dialog, not the note's focus", async () => {
    api.hangarInstalled.mockResolvedValue(true);
    api.hangarSessions.mockResolvedValue({ status: "busy" });
    await render();
    await openMenu();
    const item = menuItems().find((each) => each.textContent === t("hangar.send"));
    if (!item) throw new Error("send item missing");
    await press(item);
    expect(container.querySelector(".to-hangar-line")?.textContent).toContain(t("hangar.busy"));
    const dialog = container.querySelector<HTMLDialogElement>(".to-hangar-dialog");
    if (!dialog) throw new Error("dialog missing");
    await act(async () => {
      dialog.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await Promise.resolve();
    });
    await settle();
    expect(container.querySelector(".to-hangar-dialog")).toBeNull();
  });
});

describe("sticky note: untick all (ADR 0024)", () => {
  function menuItemNamed(label: string): HTMLButtonElement | undefined {
    return Array.from(container.querySelectorAll<HTMLButtonElement>(".note-menu .menu-item")).find(
      (item) => item.textContent === label,
    );
  }
  async function openMenu() {
    const more = container.querySelector<HTMLButtonElement>(
      `.note-head button[aria-label="${t("note.menu")}"]`,
    );
    if (!more) throw new Error("menu button missing");
    await act(async () => {
      more.click();
      await Promise.resolve();
    });
  }

  it("offers it only while a task is ticked, and unticks through the editor", async () => {
    editor.unticked = 0;
    await render();
    await openMenu();
    expect(menuItemNamed(t("tasks.untickAll"))).toBeUndefined();
    await openMenu();
    await type("Einkaufen\n- [x] Milch");
    await openMenu();
    const item = menuItemNamed(t("tasks.untickAll"));
    if (!item) throw new Error("untick missing");
    await act(async () => {
      item.click();
      await Promise.resolve();
    });
    expect(editor.unticked).toBe(1);
    expect(container.querySelector(".note-menu")).toBeNull();
  });
});

describe("note window with tabs", () => {
  const two = {
    onTop: false,
    tabs: [
      { tab: 1, title: "Einkaufen", color: "lemon", active: true, own: true },
      { tab: 2, title: "Reise", color: "mint", active: false, own: false },
    ],
  };

  beforeEach(() => {
    api.noteTabs.mockResolvedValue(two);
  });

  function must<T>(value: T | undefined): T {
    if (value === undefined) throw new Error("missing");
    return value;
  }

  const tabs = () => [...container.querySelectorAll<HTMLButtonElement>("[role=tab]")];

  function labelled(label: string): HTMLButtonElement {
    return get(`[aria-label="${label}"]`, HTMLButtonElement);
  }

  async function click(element: HTMLElement) {
    await act(async () => {
      element.click();
      await Promise.resolve();
    });
    await settle();
  }

  async function press(target: EventTarget, key: string, more: KeyboardEventInit = {}) {
    await act(async () => {
      target.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, ...more }));
      await Promise.resolve();
    });
    await settle();
  }

  it("shows no strip for an ordinary sticky note", async () => {
    api.noteTabs.mockResolvedValue({ tabs: [], onTop: false });
    await render();
    expect(container.querySelector("[role=tablist]")).toBeNull();
    await press(window, "Tab", { ctrlKey: true });
    expect(api.activateTab).not.toHaveBeenCalled();
  });

  it.each(["hangar", "paper"] as const)("names its tabs in the look %s", async (look) => {
    await render(look);
    expect(get("[role=tablist]", HTMLDivElement).getAttribute("aria-label")).toBe(t("note.tabs"));
    expect(tabs().map((tab) => [tab.textContent, tab.getAttribute("aria-selected")])).toEqual([
      ["Einkaufen", "true"],
      ["Reise", "false"],
    ]);
    expect(tabs().map((tab) => tab.tabIndex)).toEqual([0, -1]);
  });

  it.each(["hangar", "paper"] as const)("puts the plus after the last tab in %s", async (look) => {
    api.noteTabs.mockResolvedValueOnce({ tabs: [], onTop: false });
    await render(look);
    const plus = () => [...container.querySelectorAll(`[aria-label="${t("note.new")}"]`)];
    expect(plus()).toHaveLength(1);
    expect(must(plus()[0]).closest(".note-head")).not.toBeNull();
    await request("tabs");
    expect(plus()).toHaveLength(1);
    // Beside the list, not in it: a tablist holds tabs only.
    expect(must(plus()[0]).previousElementSibling).toBe(get("[role=tablist]", HTMLDivElement));
  });

  it("gives each tab the color of its own note", async () => {
    await render();
    const heads = tabs().map((tab) =>
      must(tab.parentElement ?? undefined).style.getPropertyValue("--note-head"),
    );
    expect([noteTone("lemon", "light").header, noteTone("lemon", "dark").header]).toContain(
      heads[0],
    );
    expect([noteTone("mint", "light").header, noteTone("mint", "dark").header]).toContain(heads[1]);
  });

  const titles = () => tabs().map((tab) => tab.textContent);

  /** Two tabs of 100 px side by side, which jsdom does not lay out. */
  async function drag(tab: HTMLElement, by: number) {
    const list = get("[role=tablist]", HTMLDivElement);
    list.setPointerCapture = () => undefined;
    list.getBoundingClientRect = () => new DOMRect(0, 0, 400, 30);
    [...container.querySelectorAll<HTMLElement>(".note-tab")].forEach((each, at) => {
      Object.defineProperty(each, "offsetLeft", { configurable: true, value: at * 102 });
      Object.defineProperty(each, "offsetWidth", { configurable: true, value: 100 });
    });
    const send = (type: string, clientX: number, buttons: number) => {
      act(() => {
        tab.dispatchEvent(new MouseEvent(type, { bubbles: true, button: 0, buttons, clientX }));
      });
    };
    send("pointerdown", 150, 1);
    send("pointermove", 150 + by, 1);
    send("pointerup", 150 + by, 0);
    await click(tab);
  }

  it("moves a dragged tab and does not switch to it", async () => {
    await render();
    await drag(must(tabs()[1]), -80);
    expect(api.moveTab).toHaveBeenCalledWith(2, 0);
    expect(titles()).toEqual(["Reise", "Einkaufen"]);
    expect(api.activateTab).not.toHaveBeenCalled();
  });

  it("takes a press that hardly moves as a click", async () => {
    await render();
    await drag(must(tabs()[1]), 3);
    expect(api.moveTab).not.toHaveBeenCalled();
    expect(api.activateTab).toHaveBeenCalledWith(2);
  });

  it("brings the order back when the move is refused", async () => {
    api.moveTab.mockRejectedValue(new Error("refused"));
    await render();
    await drag(must(tabs()[1]), -80);
    expect(titles()).toEqual(["Einkaufen", "Reise"]);
  });

  it("moves the focused tab by the keys and keeps its focus", async () => {
    await render();
    const first = must(tabs()[0]);
    first.focus();
    await press(first, "PageUp", { ctrlKey: true, shiftKey: true });
    expect(api.moveTab).not.toHaveBeenCalled();
    await press(first, "PageDown", { ctrlKey: true, shiftKey: true });
    expect(api.moveTab).toHaveBeenCalledWith(1, 1);
    expect(titles()).toEqual(["Reise", "Einkaufen"]);
    expect(document.activeElement).toBe(tabs()[1]);
  });

  it("follows the backend when the tabs change", async () => {
    api.noteTabs.mockResolvedValueOnce({ tabs: [], onTop: false });
    await render();
    expect(tabs()).toHaveLength(0);
    await request("tabs");
    expect(tabs()).toHaveLength(2);
  });

  it("saves before it switches, by click and by Ctrl+Tab", async () => {
    await render();
    await type("Milch");
    await click(must(tabs()[1]));
    expect(api.writeSticky).toHaveBeenCalledWith("Milch", "v1");
    expect(api.activateTab).toHaveBeenCalledWith(2);
    api.activateTab.mockClear();
    await press(window, "Tab", { ctrlKey: true, shiftKey: true });
    expect(api.activateTab).toHaveBeenCalledWith(2);
  });

  it("stays on its tab and says why when it cannot save", async () => {
    api.writeSticky.mockRejectedValue("disk-full");
    await render();
    await type("Milch");
    await click(must(tabs()[1]));
    await press(window, "Tab", { ctrlKey: true });
    expect(api.activateTab).not.toHaveBeenCalled();
    expect(container.querySelector(".note-error")).not.toBeNull();
  });

  it("moves the focus with the arrow keys without switching, and closes with Delete", async () => {
    await render();
    await focus(must(tabs()[0]));
    await press(must(tabs()[0]), "ArrowRight");
    expect(document.activeElement).toBe(tabs()[1]);
    expect(api.activateTab).not.toHaveBeenCalled();
    await press(must(tabs()[1]), "Delete");
    expect(api.closeTab).toHaveBeenCalledWith(2);
  });

  const rowsOf = (...numbers: number[]) =>
    numbers.map((tab) => ({
      tab,
      title: `Notiz ${String(tab)}`,
      color: "lemon",
      active: tab === 1,
      own: tab === 1,
    }));

  it.each([
    { closed: 2, takes: 3 },
    { closed: 3, takes: 2 },
  ])("gives the focus of tab $closed, closed by key, to tab $takes", async (row) => {
    api.noteTabs.mockResolvedValue({ tabs: rowsOf(1, 2, 3), onTop: false });
    await render();
    const tab = must(document.getElementById(`note-tab-${String(row.closed)}`) ?? undefined);
    await focus(tab);
    await press(tab, "Delete");
    api.noteTabs.mockResolvedValue({ tabs: rowsOf(1, row.takes), onTop: false });
    await request("tabs");
    expect(document.activeElement?.id).toBe(`note-tab-${String(row.takes)}`);
  });

  it.each(["key", "cross"] as const)(
    "goes on in the text once the strip is gone (%s)",
    async (by) => {
      await render();
      const cross = labelled(t("note.closeTab", { title: "Reise" }));
      if (by === "key") {
        await focus(must(tabs()[1]));
        await press(must(tabs()[1]), "Delete");
      } else {
        cross.focus();
        await click(cross);
      }
      api.noteTabs.mockResolvedValue({ tabs: [], onTop: false });
      await request("tabs");
      expect(document.activeElement).toBe(get(".cm-content", HTMLDivElement));
    },
  );

  it("leaves the focus alone when the tab could not be closed", async () => {
    api.closeTab.mockRejectedValueOnce("not-saved");
    await render();
    const tab = must(tabs()[1]);
    await focus(tab);
    await press(tab, "Delete");
    await request("tabs");
    expect(document.activeElement).toBe(tab);
  });

  it("closes all tabs with the window's cross, an empty new note left to the backend", async () => {
    api.getSticky.mockResolvedValue({ ...note, text: "", autoTitled: true });
    await render();
    await click(labelled(t("note.closeAll")));
    expect(api.closeTabs).toHaveBeenCalledTimes(1);
    expect(api.closeNote).not.toHaveBeenCalled();
    expect(api.deleteNote).not.toHaveBeenCalled();
  });

  it("takes no more text while the other tabs are asked, and again when they refuse", async () => {
    let refuse: (reason: string) => void = () => undefined;
    api.closeTabs.mockReturnValueOnce(
      new Promise((_resolve, reject) => {
        refuse = reject;
      }),
    );
    await render();
    await click(labelled(t("note.closeAll")));
    expect(editor.locks.at(-1)).toBe(true);
    await act(async () => {
      refuse("not-saved");
      await Promise.resolve();
    });
    await settle();
    expect(editor.locks.at(-1)).toBe(false);
  });

  it("closes all tabs only on a second try when this one cannot save", async () => {
    api.writeSticky.mockRejectedValue("disk-full");
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await render();
    await type("Milch");
    await request("close");
    expect(api.closeTabs).not.toHaveBeenCalled();
    now.mockReturnValue(1_002_000);
    await request("close");
    expect(api.closeTabs).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });

  it("puts back its own note with the cross on its tab, saved first", async () => {
    await render();
    await type("Milch");
    await click(labelled(t("note.closeTab", { title: "Einkaufen" })));
    expect(api.writeSticky).toHaveBeenCalledWith("Milch", "v1");
    expect(api.closeTab).toHaveBeenCalledWith(1);
    expect(api.closeNote).not.toHaveBeenCalled();
  });

  it("moves its note to its own window from the menu", async () => {
    await render();
    await click(labelled(t("note.menu")));
    const item = [...container.querySelectorAll<HTMLButtonElement>("[role=menuitem]")].find(
      (each) => each.textContent === t("note.toOwnWindow"),
    );
    expect(item).toBeDefined();
    await click(must(item));
    expect(api.detachTab).toHaveBeenCalledWith(1);
  });

  it("answers a flush request with not saved while the text is over the limit", async () => {
    await render();
    await type("x".repeat(1024 * 1024 + 1));
    await request("flush");
    expect(api.noteFlushed).toHaveBeenCalledWith(false);
  });

  it("keeps the strip and Ctrl+Tab when its note cannot be loaded", async () => {
    api.getSticky.mockRejectedValue("not-found");
    await render();
    expect(tabs()).toHaveLength(2);
    await press(window, "Tab", { ctrlKey: true });
    expect(api.activateTab).toHaveBeenCalledWith(2);
  });

  it("takes the focus to the text only after a switch", async () => {
    await render();
    const text = get(".cm-content", HTMLDivElement);
    const elsewhere = () => {
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    };
    elsewhere();
    await request("tabs");
    expect(document.activeElement).not.toBe(text);
    const [own, other] = two.tabs;
    api.noteTabs.mockResolvedValue({
      onTop: false,
      tabs: [
        { ...own, active: false },
        { ...other, active: true },
      ],
    });
    await request("tabs");
    api.noteTabs.mockResolvedValue(two);
    elsewhere();
    await request("tabs");
    expect(document.activeElement).toBe(text);
  });

  // This window is only in sight while its own tab is the shown one, so rows from before the
  // last switch must not mark another tab (ADR 0043).
  it("marks its own tab although its rows still name another one", async () => {
    const [own, other] = two.tabs;
    api.noteTabs.mockResolvedValue({
      onTop: false,
      tabs: [
        { ...own, active: false },
        { ...other, active: true },
      ],
    });
    await render();
    expect(tabs().map((tab) => tab.getAttribute("aria-selected"))).toEqual(["true", "false"]);
    const panel = get("[role=tabpanel]", HTMLDivElement);
    expect(panel.getAttribute("aria-labelledby")).toBe(tabs()[0]?.id);
    await click(must(tabs()[1]));
    expect(api.activateTab).toHaveBeenLastCalledWith(2);
    api.activateTab.mockClear();
    await press(window, "Tab", { ctrlKey: true });
    expect(api.activateTab).toHaveBeenCalledWith(2);
  });

  it("names the text as the panel of the shown tab", async () => {
    await render();
    const panel = get("[role=tabpanel]", HTMLDivElement);
    const [shown, other] = tabs();
    expect(shown?.getAttribute("aria-controls")).toBe(panel.id);
    expect(other?.hasAttribute("aria-controls")).toBe(false);
    expect(panel.getAttribute("aria-labelledby")).toBe(shown?.id);
  });

  it("asks for one switch at a time", async () => {
    let done: (value: null) => void = () => undefined;
    api.activateTab.mockReturnValue(
      new Promise((resolve) => {
        done = resolve;
      }),
    );
    await render();
    await press(window, "Tab", { ctrlKey: true });
    await press(window, "Tab", { ctrlKey: true });
    expect(api.activateTab).toHaveBeenCalledTimes(1);
    await act(async () => {
      done(null);
      await Promise.resolve();
    });
    await settle();
    await press(window, "Tab", { ctrlKey: true });
    expect(api.activateTab).toHaveBeenCalledTimes(2);
  });

  it("has one request for its tabs under way and at most one waiting", async () => {
    await render();
    api.noteTabs.mockClear();
    let answer: (value: unknown) => void = () => undefined;
    api.noteTabs.mockReturnValueOnce(
      new Promise((resolve) => {
        answer = resolve;
      }),
    );
    await request("tabs");
    await request("tabs");
    await request("tabs");
    expect(api.noteTabs).toHaveBeenCalledTimes(1);
    await act(async () => {
      answer(two);
      await Promise.resolve();
    });
    await settle();
    expect(api.noteTabs).toHaveBeenCalledTimes(2);
  });

  it("deletes nothing while the text is over the limit", async () => {
    await render();
    await type("x".repeat(1024 * 1024 + 1));
    await request("delete");
    expect(api.deleteNote).not.toHaveBeenCalled();
    expect(api.noteFlushed).toHaveBeenCalledWith(false);
  });

  it("says when a tab to close did not answer, and what closing again costs", async () => {
    api.closeTab.mockRejectedValueOnce("no-answer");
    await render();
    const cross = () => labelled(t("note.closeTab", { title: "Reise" }));
    await click(cross());
    expect(container.textContent).toContain(t("note.tabUnanswered"));
    await click(cross());
    expect(api.closeTab).toHaveBeenCalledTimes(2);
    expect(container.textContent).not.toContain(t("note.tabUnanswered"));
  });

  it("says the same when the window's cross meets a tab that does not answer", async () => {
    api.closeTabs.mockRejectedValueOnce("no-answer");
    await render();
    await click(labelled(t("note.closeAll")));
    expect(container.textContent).toContain(t("note.tabUnanswered"));
    await click(labelled(t("note.closeAll")));
    expect(api.closeTabs).toHaveBeenCalledTimes(2);
  });

  it("shows no such notice for a tab that came to the front instead", async () => {
    api.closeTab.mockRejectedValueOnce("not-saved");
    await render();
    await click(labelled(t("note.closeTab", { title: "Reise" })));
    expect(container.textContent).not.toContain(t("note.tabUnanswered"));
  });

  it("asks again for its tabs while the backend is still busy with the last request", async () => {
    api.noteTabs.mockResolvedValueOnce(null);
    await render();
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 250));
    });
    expect(api.noteTabs).toHaveBeenCalledTimes(2);
    expect(tabs()).toHaveLength(2);
  });

  it("scrolls the whole tab into sight when the arrow keys reach it, its cross too", async () => {
    await render();
    const scrolled: Element[] = [];
    const spy = vi.spyOn(HTMLElement.prototype, "scrollIntoView").mockImplementation(function (
      this: HTMLElement,
    ) {
      scrolled.push(this);
    });
    await focus(must(tabs()[0]));
    await press(must(tabs()[0]), "End");
    spy.mockRestore();
    expect(scrolled.at(-1)).toBe(must(tabs()[1]).parentElement);
  });
});

describe("sticky note: ready to be shown", () => {
  const strip = {
    onTop: false,
    tabs: [
      { tab: 1, title: "Einkaufen", color: "lemon", active: true, own: true },
      { tab: 2, title: "Reise", color: "mint", active: false, own: false },
    ],
  };

  function deferred<T>() {
    let resolve: (value: T) => void = () => undefined;
    const promise = new Promise<T>((done) => {
      resolve = done;
    });
    return { promise, resolve };
  }

  afterEach(() => {
    vi.useRealTimers();
    delete document.documentElement.dataset.noteFont;
    Reflect.deleteProperty(document, "fonts");
  });

  it("waits for the tabs and reports with the strip drawn", async () => {
    const answer = deferred<typeof strip>();
    api.noteTabs.mockReturnValue(answer.promise);
    const strips: boolean[] = [];
    api.windowReady.mockImplementation(() => {
      strips.push(container.querySelector("[role=tablist]") !== null);
      return Promise.resolve(null);
    });
    await render();
    expect(strips).toEqual([]);
    await act(async () => {
      answer.resolve(strip);
      await Promise.resolve();
    });
    await settle();
    expect(strips).toEqual([true]);
  });

  it("is shown although its tabs cannot be read", async () => {
    api.noteTabs.mockRejectedValue("not-allowed");
    await render();
    expect(api.windowReady).toHaveBeenCalledTimes(1);
  });

  it("waits while the backend is still busy with the tabs", async () => {
    vi.useFakeTimers();
    api.noteTabs.mockResolvedValueOnce(null).mockResolvedValue(strip);
    await render();
    expect(api.windowReady).not.toHaveBeenCalled();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(200);
    });
    expect(api.windowReady).toHaveBeenCalledTimes(1);
  });

  function slowFont(load: () => Promise<unknown>) {
    document.documentElement.dataset.noteFont = "inter";
    Object.defineProperty(document, "fonts", { configurable: true, value: { load } });
  }

  it("waits for the chosen font of the notes", async () => {
    const font = deferred<null>();
    slowFont(() => font.promise);
    await render();
    expect(api.windowReady).not.toHaveBeenCalled();
    await act(async () => {
      font.resolve(null);
      await Promise.resolve();
    });
    await settle();
    expect(api.windowReady).toHaveBeenCalledTimes(1);
  });

  it("does not wait long for a font that does not come", async () => {
    vi.useFakeTimers();
    slowFont(() => new Promise(() => undefined));
    await render();
    expect(api.windowReady).not.toHaveBeenCalled();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(400);
    });
    expect(api.windowReady).toHaveBeenCalledTimes(1);
  });
});

describe("note window and dictation", () => {
  const words = { kind: "text", id: 1, text: "und Brot" } as const;
  const failed = { kind: "failed", id: 1, reason: "recognition" } as const;

  it("writes the words and saves them before it closes", async () => {
    await render();
    await speak();
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    await heard(words);
    expect(api.writeSticky).toHaveBeenCalledWith("Einkaufen und Brot", "v1");
    expect(api.closeNote).toHaveBeenCalledTimes(1);
  });

  it("stays after a failed recognition and closes when asked again", async () => {
    await render();
    await speak();
    await request("close");
    await heard(failed);
    expect(api.closeNote).not.toHaveBeenCalled();
    await request("close");
    expect(api.closeNote).toHaveBeenCalledTimes(1);
  });

  it("answers a flush with 'not saved' while words are only kept, and stays open once", async () => {
    await render();
    editor.refuses = true;
    await speak();
    await request("flush");
    expect(api.noteFlushed).not.toHaveBeenCalled();
    await heard(words);
    expect(api.noteFlushed).toHaveBeenLastCalledWith(false);
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await request("close");
    expect(api.closeNote).not.toHaveBeenCalled();
    now.mockReturnValue(1_002_000);
    await request("close");
    expect(api.closeNote).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });

  it("switches the tab only once the words are written", async () => {
    api.noteTabs.mockResolvedValue({
      tabs: [
        { tab: 1, title: "Einkaufen", color: "lemon", active: true, own: true },
        { tab: 2, title: "Anderes", color: "mint", active: false, own: false },
      ],
      onTop: false,
    });
    await render();
    await speak();
    const other = [...container.querySelectorAll<HTMLElement>('[role="tab"]')][1];
    await act(async () => {
      other?.click();
      await Promise.resolve();
    });
    await settle();
    expect(api.activateTab).not.toHaveBeenCalled();
    await heard(words);
    expect(editor.spoken).toEqual(["und Brot"]);
    expect(api.activateTab).toHaveBeenCalledWith(2);
  });

  it("goes into the trash only with the words in it", async () => {
    await render();
    await speak();
    await request("delete");
    expect(api.deleteNote).not.toHaveBeenCalled();
    await heard(words);
    expect(api.writeSticky).toHaveBeenCalledWith("Einkaufen und Brot", "v1");
    expect(api.deleteNote).toHaveBeenCalledTimes(1);
  });
});

describe("a question of the chat that waits", () => {
  const open = () =>
    container.querySelector<HTMLButtonElement>(`button[aria-label="${t("chat.title")}"]`);
  const openMenu = () =>
    press(get(`.note-head button[aria-label="${t("note.menu")}"]`, HTMLButtonElement));
  const waiting = () => container.querySelector(".note-chat .chat-consent");

  it.each([
    [
      "Hangar is not installed any more",
      async () => {
        api.hangarInstalled.mockResolvedValue(false);
        await openMenu();
      },
    ],
    [
      "the question whether Hangar is there fails",
      async () => {
        api.hangarInstalled.mockRejectedValue(new Error("busy"));
        await openMenu();
      },
    ],
  ])("stays in sight when %s", async (_name, change) => {
    api.hangarInstalled.mockResolvedValue(true);
    await render();
    const button = open();
    if (!button) throw new Error("chat button missing");
    await press(button);
    await askChat(container, act);
    expect(waiting()).not.toBeNull();
    await change();
    expect(waiting()).not.toBeNull();
  });
});
