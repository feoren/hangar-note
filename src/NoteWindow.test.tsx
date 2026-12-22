// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { OpenedNote, Status } from "./api";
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
    onCloseRequested: listener("close"),
    onDeleteRequested: listener("delete"),
    onFlushRequested: listener("flush"),
    onChangedOutside: listener("outside"),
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
  getSticky: api.getSticky,
  getStatus: api.getStatus,
  getDriveSyncStatus: api.getDriveSyncStatus,
  onDriveSyncChanged: vi.fn(() => Promise.resolve(() => undefined)),
  renameNote: api.renameNote,
  writeSticky: api.writeSticky,
  deleteNote: api.deleteNote,
  noteFlushed: api.noteFlushed,
  closeNote: api.closeNote,
  onCloseRequested: api.onCloseRequested,
  onDeleteRequested: api.onDeleteRequested,
  onFlushRequested: api.onFlushRequested,
  onChangedOutside: api.onChangedOutside,
  onLookChanged: api.onLookChanged,
  newSticky: vi.fn(() => Promise.resolve()),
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
  windowReady: vi.fn(() => Promise.resolve(null)),
}));

vi.mock("./clipboard", () => ({ copyText: api.copyText }));

// The real editor needs layout; a contenteditable stands in for it and reports its changes.
const editor = vi.hoisted(() => {
  const state: {
    options: EditorOptions | null;
    loads: string[];
    created: number;
    numbers: boolean[];
    unticked: number;
    /** The pasted image on its way, as the real editor answers it. */
    pending: Promise<void> | null;
  } = { options: null, loads: [], created: 0, numbers: [], unticked: 0, pending: null };
  return state;
});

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
      focus: () => {
        content.focus();
      },
      format: vi.fn(),
      load: (text: string) => {
        editor.loads.push(text);
      },
      toggleTask: vi.fn(),
      untickAll: () => {
        editor.unticked += 1;
        return 1;
      },
      setReadOnly: vi.fn(),
      pendingImages: () => editor.pending,
      setLineNumbers: (on: boolean) => {
        editor.numbers.push(on);
      },
      destroy: () => {
        content.remove();
      },
    };
  },
}));

const { NoteWindow } = await import("./NoteWindow");
const { STICKY_LINE_NUMBERS_KEY } = await import("./stickyLineNumbers");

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

async function request(event: "delete" | "flush" | "close" | "look" | "outside") {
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
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  outside.remove();
  api.handlers.clear();
  editor.loads = [];
  editor.created = 0;
  editor.numbers = [];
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
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, ID);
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
    expect(api.deleteNote).toHaveBeenCalledWith(GENERAL, ID);
    expect(api.renameNote).not.toHaveBeenCalled();
    expect(api.closeNote).not.toHaveBeenCalled();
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
    expect(api.getSticky).toHaveBeenCalledTimes(1);
    expect(container.textContent).toContain(t("notes.reloadDiscards"));
    await press(buttonNamed(t("notes.reloadCancel")));
    expect(container.textContent).toContain(t("error.changed"));
    expect(api.getSticky).toHaveBeenCalledTimes(1);
    // Confirmed: the note as it is now, and saving goes on with its version.
    api.getSticky.mockResolvedValue({ ...note, text: "Von außen", version: "v7" });
    api.writeSticky.mockResolvedValue("v8");
    await press(buttonNamed(t("notes.reloadNote")));
    await press(buttonNamed(t("notes.reloadConfirm")));
    expect(api.getSticky).toHaveBeenCalledTimes(2);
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
    expect(editor.loads).toEqual(["Von Hangar"]);
    await type("Von Hangar, weiter");
    await request("flush");
    expect(api.writeSticky).toHaveBeenLastCalledWith("Von Hangar, weiter", "v9");
  });

  it("keeps typed text that waits for its save; that save then asks first", async () => {
    await render();
    await type("Meins");
    api.getSticky.mockResolvedValue({ ...note, text: "Von Hangar", version: "v9" });
    await request("outside");
    expect(editor.loads).toEqual([]);
  });

  it("ignores its own save (the version did not change)", async () => {
    await render();
    await request("outside");
    expect(editor.loads).toEqual([]);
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
