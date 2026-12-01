// @vitest-environment happy-dom
// A shared project note on the desktop (ADR 0021 and 0022, "Sticky notes and sending"): the line
// it shows for a vault that does not open, its saves against the version it read, a copy it goes
// on in, and "Send to Hangar" with Hangar's question for a team note under an old key.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { openHub } from "./api";
import type { EditorOptions } from "./editor";
import { createTranslator, I18nContext } from "./i18n";
import type { SharedStatus, StickyNote } from "./sharedNotes";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const COPY = "2c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const KEY = "0123456789abcdef0123456789abcdef";
const LABEL = "shared-note-0";
const V1 = "a".repeat(64);
const V2 = "b".repeat(64);
const OPEN: SharedStatus = {
  state: "unlocked",
  uncommitted: 0,
  ignored: false,
  unreadable: 0,
  resolved: [],
};

function sticky(oldKey = false): StickyNote {
  return {
    folderKey: KEY,
    note: {
      id: ID,
      title: "Plan",
      text: "Plan\nfirst",
      version: V1,
      createdAt: 1,
      updatedAt: 2,
      oldKey,
    },
    look: { color: "mint", onTop: false, seeThrough: false },
  };
}

const api = vi.hoisted(() => {
  const handlers = new Map<string, () => void>();
  const listener = (event: string) =>
    vi.fn((id: string, handler: () => void) => {
      handlers.set(`${event}:${id}`, handler);
      return Promise.resolve(() => undefined);
    });
  return {
    handlers,
    noteFlushed: vi.fn(),
    hangarInstalled: vi.fn(),
    hangarSessions: vi.fn(),
    hangarWaiting: vi.fn(),
    windowReady: vi.fn(),
    onCloseRequested: listener("close"),
    onFlushRequested: listener("flush"),
    onSharedStickyChanged: listener("changed"),
    status: vi.fn(),
    read: vi.fn(),
    save: vi.fn(),
    rename: vi.fn(),
    setLook: vi.fn(),
    close: vi.fn(),
    send: vi.fn(),
  };
});

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  noteFlushed: api.noteFlushed,
  onCloseRequested: api.onCloseRequested,
  onFlushRequested: api.onFlushRequested,
  openHub: vi.fn(() => Promise.resolve(null)),
  windowReady: api.windowReady,
  hangarInstalled: api.hangarInstalled,
  hangarSessions: api.hangarSessions,
  hangarWaiting: api.hangarWaiting,
  onHangarSessionsChanged: vi.fn(() => Promise.resolve(() => undefined)),
  onHangarWaitingChanged: vi.fn(() => Promise.resolve(() => undefined)),
}));

vi.mock("./sharedApi", () => ({
  onSharedStickyChanged: api.onSharedStickyChanged,
  sharedStickyStatus: api.status,
  sharedStickyRead: api.read,
  sharedStickySave: api.save,
  sharedStickyRename: api.rename,
  sharedStickySetLook: api.setLook,
  sharedStickyClose: api.close,
  sendSharedStickyToHangar: api.send,
}));

vi.mock("./clipboard", () => ({ copyText: vi.fn(() => Promise.resolve(true)) }));

const editor = vi.hoisted(() => {
  const state: {
    options: EditorOptions | null;
    created: number;
    loads: string[];
    unticked: number;
  } = {
    options: null,
    created: 0,
    loads: [],
    unticked: 0,
  };
  return state;
});

vi.mock("./editor", () => ({
  createNoteEditor: (parent: HTMLElement, options: EditorOptions) => {
    editor.options = options;
    editor.created += 1;
    const content = document.createElement("div");
    content.className = "cm-content";
    parent.append(content);
    return {
      focus: vi.fn(),
      format: vi.fn(),
      load: (text: string) => {
        editor.loads.push(text);
      },
      setLineNumbers: vi.fn(),
      untickAll: () => {
        editor.unticked += 1;
        return 1;
      },
      destroy: () => {
        content.remove();
      },
    };
  },
}));

const { SharedNoteWindow } = await import("./SharedNoteWindow");

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;

async function settle() {
  await act(async () => {
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

async function render() {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <SharedNoteWindow label={LABEL} theme="light" colorNames={{}} look="hangar" language="de" />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

async function request(event: "flush" | "close" | "changed") {
  const handler = api.handlers.get(`${event}:${LABEL}`);
  expect(handler, event).toBeDefined();
  await act(async () => {
    handler?.();
    await Promise.resolve();
  });
  await settle();
}

async function type(text: string) {
  await act(async () => {
    editor.options?.onChange(text);
    await Promise.resolve();
  });
}

async function press(element: HTMLElement) {
  await act(async () => {
    element.click();
    await Promise.resolve();
  });
  await settle();
}

function menuItem(text: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')).find(
    (each) => each.textContent === text,
  );
  if (!found) throw new Error(`${text} missing`);
  return found;
}

async function openMenu() {
  const button = container.querySelector<HTMLButtonElement>("[aria-haspopup=menu]");
  if (!button) throw new Error("menu missing");
  await press(button);
}

function body(): HTMLElement {
  const element = container.querySelector<HTMLElement>(".note-body");
  if (!element) throw new Error("body missing");
  return element;
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.status.mockResolvedValue(OPEN);
  api.read.mockResolvedValue(sticky());
  api.save.mockResolvedValue({ outcome: "saved", version: V2 });
  api.rename.mockResolvedValue(V2);
  api.close.mockResolvedValue(null);
  api.noteFlushed.mockResolvedValue(null);
  api.windowReady.mockResolvedValue(null);
  api.hangarInstalled.mockResolvedValue(true);
  api.hangarSessions.mockResolvedValue({
    status: "ok",
    sessions: [{ id: 7, title: "Claude", program: "claude", folderName: null, state: "idle" }],
  });
  api.hangarWaiting.mockResolvedValue([]);
  api.send.mockResolvedValue({ result: "waiting" });
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  api.handlers.clear();
  editor.options = null;
  editor.created = 0;
  editor.loads = [];
  editor.unticked = 0;
  vi.clearAllMocks();
});

describe("a shared note on the desktop", () => {
  it("shows its text while its vault is open and saves against the version it read", async () => {
    await render();
    expect(api.windowReady).toHaveBeenCalled();
    expect(editor.created).toBe(1);
    expect(editor.options?.text).toBe("Plan\nfirst");
    expect(body().hidden).toBe(false);
    await type("Plan\nsecond");
    await request("flush");
    expect(api.save).toHaveBeenCalledWith(ID, "Plan\nsecond", V1, "andere Fassung");
    expect(api.noteFlushed).toHaveBeenCalledWith(true);
    // The next save writes against the version the first one answered.
    await type("Plan\nthird");
    await request("flush");
    expect(api.save).toHaveBeenLastCalledWith(ID, "Plan\nthird", V2, "andere Fassung");
  });

  it("shows one calm line instead of the text while its vault is locked, and opens later", async () => {
    api.status.mockResolvedValue({ state: "locked", reason: "needsCode" });
    await render();
    expect(api.windowReady).toHaveBeenCalled();
    expect(api.read).not.toHaveBeenCalled();
    expect(editor.created).toBe(0);
    expect(container.textContent).toContain(t("sharedNotes.lockedLine"));
    expect(body().hidden).toBe(true);
    // The code is entered in the notes area: the line leads there.
    const allNotes = [
      ...container.querySelectorAll<HTMLButtonElement>(".shared-sticky-line button"),
    ];
    expect(allNotes.map((button) => button.textContent)).toEqual([t("note.allNotes")]);
    act(() => {
      allNotes[0]?.click();
    });
    expect(openHub).toHaveBeenCalledTimes(1);
    // The vault opened (the notes area unlocked it): the backend says so, the text comes.
    api.status.mockResolvedValue(OPEN);
    await request("changed");
    expect(editor.created).toBe(1);
    expect(container.textContent).not.toContain(t("sharedNotes.lockedLine"));
  });

  it("says calmly that Hangar must run for a team's note and keeps typed text", async () => {
    await render();
    await type("Plan\nmine");
    api.status.mockResolvedValue({ state: "team", reason: "hangarNotRunning" });
    api.save.mockRejectedValue("hangar-not-running");
    await request("changed");
    expect(container.textContent).toContain(t("sharedNotes.teamStartHangar"));
    await request("flush");
    expect(api.noteFlushed).toHaveBeenLastCalledWith(false);
    // The text that waits stays visible under the line, never dropped.
    expect(body().hidden).toBe(false);
    expect(container.textContent).toContain(t("sharedNotes.errorStartHangarSave"));
  });

  it("goes on in the copy when another app saved the note meanwhile", async () => {
    api.save.mockResolvedValueOnce({
      outcome: "savedAsCopy",
      id: COPY,
      title: "Plan (x)",
      version: V2,
    });
    await render();
    await type("Plan\nmine");
    await request("flush");
    expect(container.textContent).toContain(t("sharedNotes.savedAsCopy", { title: "Plan (x)" }));
    await type("Plan\nmore");
    await request("flush");
    expect(api.save).toHaveBeenLastCalledWith(COPY, "Plan\nmore", V2, "andere Fassung");
  });

  it("says that a note deleted elsewhere is gone", async () => {
    api.read.mockRejectedValue("not-found");
    await render();
    expect(container.textContent).toContain(t("sharedNotes.errorNotFound"));
  });

  it("closes after it saved, and stays with a copy offer while it cannot", async () => {
    await render();
    await type("Plan\nunsaved");
    api.save.mockRejectedValue("disk-full");
    await request("close");
    expect(api.close).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("note.closeUnsaved"));
    api.save.mockResolvedValue({ outcome: "saved", version: V2 });
    await request("close");
    expect(api.close).toHaveBeenCalled();
  });

  it("lets go of its text while the vault is locked and reads it again once it opens", async () => {
    await render();
    expect(container.querySelector(".cm-content")).not.toBeNull();
    api.status.mockResolvedValue({ state: "locked", reason: "needsCode" });
    await request("changed");
    expect(container.textContent).toContain(t("sharedNotes.lockedLine"));
    // Nothing waited for its save: the editor and its plaintext are gone.
    expect(container.querySelector(".cm-content")).toBeNull();
    api.status.mockResolvedValue(OPEN);
    await request("changed");
    expect(editor.created).toBe(2);
    expect(api.read).toHaveBeenCalledTimes(2);
  });

  it("keeps text that waits for its save while the vault is locked", async () => {
    await render();
    api.save.mockRejectedValue("disk-full");
    await type("Plan\nunsaved");
    await request("flush");
    api.status.mockResolvedValue({ state: "locked", reason: "needsCode" });
    await request("changed");
    expect(container.querySelector(".cm-content")).not.toBeNull();
    expect(body().hidden).toBe(false);
    expect(editor.created).toBe(1);
  });

  it("keeps saving when closing fails after a save", async () => {
    await render();
    await type("Plan\nbefore");
    api.close.mockRejectedValueOnce("not-allowed");
    await request("close");
    expect(api.close).toHaveBeenCalledTimes(1);
    expect(api.save).toHaveBeenLastCalledWith(ID, "Plan\nbefore", V1, "andere Fassung");
    // The window stayed: what is typed now is still saved, never dropped silently.
    await type("Plan\nafter");
    await request("flush");
    expect(api.save).toHaveBeenLastCalledWith(ID, "Plan\nafter", V2, "andere Fassung");
    expect(api.noteFlushed).toHaveBeenLastCalledWith(true);
  });

  it("changes its own look through the backend", async () => {
    api.setLook.mockResolvedValue({ color: "mint", onTop: true, seeThrough: false });
    await render();
    await openMenu();
    const onTop = container.querySelector<HTMLButtonElement>('[role="menuitemcheckbox"]');
    if (!onTop) throw new Error("keep on top missing");
    await press(onTop);
    expect(api.setLook).toHaveBeenCalledWith({ kind: "onTop", on: true });
  });
});

describe("untick all on a shared sticky note (ADR 0024)", () => {
  function menuLabels(): (string | null)[] {
    return Array.from(container.querySelectorAll('[role="menuitem"]')).map(
      (each) => each.textContent,
    );
  }

  it("offers it only while a task is ticked, and unticks through the editor", async () => {
    await render();
    await openMenu();
    expect(menuLabels()).not.toContain(t("tasks.untickAll"));
    await openMenu();
    await type("Plan\n- [x] Milch\n- [ ] Brot");
    await openMenu();
    await press(menuItem(t("tasks.untickAll")));
    expect(editor.unticked).toBe(1);
    expect(menuLabels()).not.toContain(t("tasks.untickAll"));
  });
});

describe("sending a shared sticky note to Hangar", () => {
  it("saves first, then sends to the session clicked", async () => {
    await render();
    await type("Plan\nsend me");
    await openMenu();
    await press(menuItem(t("hangar.send")));
    expect(api.save).toHaveBeenCalledWith(ID, "Plan\nsend me", V1, "andere Fassung");
    const row = container.querySelector<HTMLButtonElement>(".to-hangar-session");
    if (!row) throw new Error("session missing");
    await press(row);
    expect(api.send).toHaveBeenCalledWith(7, false);
  });

  it("sends nothing when the save fails", async () => {
    await render();
    await type("Plan\nnot saved");
    api.save.mockRejectedValue("disk-full");
    await openMenu();
    await press(menuItem(t("hangar.send")));
    expect(container.querySelector(".to-hangar-dialog")).toBeNull();
    expect(container.querySelector("[role=alertdialog]")).toBeNull();
    expect(api.send).not.toHaveBeenCalled();
  });

  it("asks Hangar's question for an old key first, with the focus on Cancel", async () => {
    api.read.mockResolvedValue(sticky(true));
    await render();
    await openMenu();
    await press(menuItem(t("hangar.send")));
    const ask = container.querySelector<HTMLElement>("[role=alertdialog]");
    if (!ask) throw new Error("question missing");
    expect(ask.textContent).toContain(t("sharedNotes.oldKeySend"));
    const [cancel, anyway] = Array.from(ask.querySelectorAll("button"));
    expect(document.activeElement).toBe(cancel);
    expect(cancel?.textContent).toBe(t("sharedNotes.cancel"));
    expect(anyway?.textContent).toBe(t("sharedNotes.sendAnyway"));
    // Cancel: nothing goes out.
    if (!cancel || !anyway) throw new Error("buttons missing");
    await press(cancel);
    expect(container.querySelector(".to-hangar-dialog")).toBeNull();
    // Asked again and answered "Send anyway": the list, and the send carries the answer.
    await openMenu();
    await press(menuItem(t("hangar.send")));
    const again = container.querySelector<HTMLElement>("[role=alertdialog]");
    const go = again?.querySelectorAll("button")[1];
    if (!go) throw new Error("send anyway missing");
    await press(go);
    const row = container.querySelector<HTMLButtonElement>(".to-hangar-session");
    if (!row) throw new Error("session missing");
    await press(row);
    expect(api.send).toHaveBeenCalledWith(7, true);
  });
});
