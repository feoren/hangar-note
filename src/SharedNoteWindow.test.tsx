// @vitest-environment happy-dom
// A shared project note on the desktop (ADR 0021 and 0022, "Sticky notes and sending"): the line
// it shows for a vault that does not open, its saves against the version it read, a copy it goes
// on in, and "Send to Hangar" with Hangar's question for a team note under an old key.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ENDED_BEFORE } from "./compositionTesting";
import { openHub } from "./api";
import type { EditorOptions, NoteEditor } from "./editor";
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
    roll: vi.fn(),
    rolled: vi.fn(),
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
  ...(await import("./dictationTestMic")).microphone,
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
  sharedStickyRoll: api.roll,
  sharedStickyRolled: api.rolled,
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
    refuses: boolean;
    found: string[];
    /** The real editor, for the tests that need it in place of the stand-in. */
    real: ((parent: HTMLElement, options: EditorOptions) => NoteEditor) | null;
  } = {
    options: null,
    real: null,
    created: 0,
    loads: [],
    unticked: 0,
    refuses: false,
    found: [],
  };
  return state;
});

vi.mock("./chatApi", async () => (await import("./chatTesting")).waitingChat);
vi.mock("./editor", () => ({
  createNoteEditor: (parent: HTMLElement, options: EditorOptions) => {
    if (editor.real !== null) return editor.real(parent, options);
    editor.options = options;
    editor.created += 1;
    const content = document.createElement("div");
    content.className = "cm-content";
    parent.append(content);
    return {
      ...chatStandIn,
      focus: vi.fn(),
      format: vi.fn(),
      find: (action: string) => {
        editor.found.push(action);
      },
      load: (text: string) => {
        editor.loads.push(text);
      },
      update: vi.fn(),
      setLineNumbers: vi.fn(),
      dictate: (text: string) => {
        if (editor.refuses) return false;
        options.onChange(`Plan\n${text}`);
        return true;
      },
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

const { askChat, chatStandIn } = await import("./chatTesting");
const { SharedNoteWindow } = await import("./SharedNoteWindow");
const { forgetDictation, heard, speak } = await import("./dictationTesting");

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
  api.rolled.mockResolvedValue(false);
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
  editor.refuses = false;
  editor.real = null;
  forgetDictation();
  vi.clearAllMocks();
});

describe("a shared note on the desktop", () => {
  it("rests like a private one and still says that it is shared (ADR 0064)", async () => {
    await render();
    const note = container.querySelector(".note");
    expect(note?.classList.contains("calm")).toBe(true);
    expect(container.querySelector(".shared-badge")?.textContent).toBe(t("sharedNotes.group"));
    act(() => {
      document.documentElement.dispatchEvent(new MouseEvent("mouseenter"));
    });
    expect(note?.classList.contains("calm")).toBe(false);
  });

  it("says that text is not saved for as long as it is not, also under the pointer", async () => {
    await render();
    api.save.mockReturnValue(new Promise(() => undefined));
    vi.useFakeTimers();
    try {
      await type("Plan\nsecond");
      act(() => {
        vi.advanceTimersByTime(3000);
      });
      const mark = () => container.querySelector(".note-head [role=status]")?.textContent;
      expect(mark()).toBe(t("notes.unsaved"));
      act(() => {
        document.documentElement.dispatchEvent(new MouseEvent("mouseenter"));
      });
      expect(mark()).toBe(t("notes.unsaved"));
    } finally {
      vi.useRealTimers();
    }
  });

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

  it("stays on a second close that came before the warning was seen", async () => {
    await render();
    await type("Plan\nunsaved");
    api.save.mockRejectedValue("disk-full");
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await request("close");
    now.mockReturnValue(1_000_300);
    await request("close");
    expect(api.close).not.toHaveBeenCalled();
    now.mockReturnValue(1_002_000);
    await request("close");
    expect(api.close).toHaveBeenCalled();
    now.mockRestore();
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

describe("a shared sticky note rolled up to its title bar (ADR 0034)", () => {
  const shown = () => {
    const element = container.querySelector(".note");
    if (!(element instanceof HTMLElement)) throw new Error("note missing");
    return element;
  };
  const doubleClick = async (target: Element) => {
    await act(async () => {
      target.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, detail: 2, button: 0 }));
      await Promise.resolve();
    });
    await settle();
  };
  const rolledStart = () => {
    api.rolled.mockResolvedValue(true);
  };

  beforeEach(() => {
    api.rolled.mockResolvedValue(false);
    api.roll.mockImplementation((on: boolean) => Promise.resolve({ rolledUp: on, saved: true }));
  });

  it("rolls up and out with a double click on the header and through the menu", async () => {
    await render();
    const head = container.querySelector(".note-head");
    if (!head) throw new Error("header missing");
    await doubleClick(head);
    expect(api.roll).toHaveBeenLastCalledWith(true);
    expect(shown().classList.contains("rolled")).toBe(true);
    expect(container.querySelector("[aria-haspopup=menu]")).toBeNull();
    await doubleClick(head);
    expect(api.roll).toHaveBeenLastCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
    await openMenu();
    await press(menuItem(t("note.rollUp")));
    expect(api.roll).toHaveBeenLastCalledWith(true);
    expect(shown().classList.contains("rolled")).toBe(true);
    // The button that takes the menu's place rolls it out again, by keyboard too.
    await press(
      container.querySelector<HTMLButtonElement>(`button[aria-label="${t("note.rollOut")}"]`) ??
        document.body,
    );
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("starts rolled up with its title in the header", async () => {
    rolledStart();
    await render();
    expect(shown().classList.contains("rolled")).toBe(true);
    expect(container.querySelector(".note-head-title")?.textContent).toBe("Plan");
    expect(api.roll).not.toHaveBeenCalled();
  });

  it("rolls out by itself when its vault stops opening, so the line is not hidden", async () => {
    rolledStart();
    await render();
    api.status.mockResolvedValue({ state: "locked", reason: "needsCode" });
    await request("changed");
    expect(api.roll).toHaveBeenCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("rolls out by itself when its note cannot be opened at all, even from a rolled-up start", async () => {
    rolledStart();
    api.status.mockRejectedValue(new Error("broken"));
    await render();
    expect(api.roll).toHaveBeenCalledWith(false);
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("keeps the roll state of the window when the note is read again", async () => {
    api.roll.mockResolvedValue({ rolledUp: false, saved: false });
    rolledStart();
    await render();
    await doubleClick(container.querySelector(".note-head") ?? document.body);
    expect(shown().classList.contains("rolled")).toBe(false);
    // The vault's state changes and the note is read again, its look claiming "rolled up": the
    // window stays as the backend's answers made it.
    const read = sticky();
    api.read.mockResolvedValue({ ...read, look: { ...read.look, rolledUp: true } });
    await request("changed");
    expect(shown().classList.contains("rolled")).toBe(false);
  });

  it("tells when rolling failed and stays as it was", async () => {
    api.roll.mockRejectedValue("denied");
    await render();
    const head = container.querySelector(".note-head");
    if (!head) throw new Error("header missing");
    await doubleClick(head);
    expect(shown().classList.contains("rolled")).toBe(false);
    expect(container.textContent).toContain(t("note.rollFailed"));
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

describe("images in a shared sticky note (ADR 0038)", () => {
  it("are refused with a short line that goes when you type", async () => {
    await render();
    act(() => {
      editor.options?.onImageRefused?.();
    });
    expect(editor.options?.images).toBeUndefined();
    expect(container.textContent).toContain(t("image.privateOnly"));
    await type("weiter");
    expect(container.textContent).not.toContain(t("image.privateOnly"));
  });
});

describe("a shared note and dictation", () => {
  const words = { kind: "text", id: 1, text: "gesagt" } as const;

  it("saves the words before it closes", async () => {
    await render();
    await speak();
    await request("close");
    expect(api.close).not.toHaveBeenCalled();
    await heard(words);
    expect(api.save).toHaveBeenCalledWith(ID, "Plan\ngesagt", V1, "andere Fassung");
    expect(api.close).toHaveBeenCalledTimes(1);
  });

  it("keeps the window while words are only kept", async () => {
    await render();
    editor.refuses = true;
    await speak();
    await request("flush");
    await heard(words);
    expect(api.noteFlushed).toHaveBeenLastCalledWith(false);
    const now = vi.spyOn(Date, "now").mockReturnValue(1_000_000);
    await request("close");
    expect(api.close).not.toHaveBeenCalled();
    now.mockReturnValue(1_002_000);
    await request("close");
    expect(api.close).toHaveBeenCalledTimes(1);
    now.mockRestore();
  });

  it("has its microphone button in the footer, where a narrow note has room for it", async () => {
    await render();
    await speak();
    const button = container.querySelector(".dictation-button");
    expect(button?.closest(".cursor-footer")).not.toBeNull();
  });
});

describe("a run of the chat in a shared note", () => {
  const open = () =>
    container.querySelector<HTMLButtonElement>(`button[aria-label="${t("chat.title")}"]`);
  const waiting = () => container.querySelector(".note-chat .chat-working");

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
    // A shared note takes models on this computer only, which ask for no consent: a run waits.
    const { chatBackend } = (await import("./chatTesting")).waitingChat;
    const here = { id: "here", name: "m", source: "Ollama", place: "local", network: false };
    chatBackend.models.mockResolvedValue({
      status: "ok",
      models: [{ ...here, target: "t", provider: "ollama", recommended: true, efforts: [] }],
      complete: true,
      chosen: "here",
      consents: [],
      providers: [{ id: "ollama", name: "Ollama", place: "local", state: "ready" }],
      efforts: {},
    });
    chatBackend.start.mockResolvedValue({ status: "started" });
    chatBackend.next.mockReturnValue(new Promise(() => undefined));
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

describe("search in a shared sticky note", () => {
  it("opens from its menu and with its key", async () => {
    editor.found = [];
    await render();
    await openMenu();
    const item = container.querySelector<HTMLButtonElement>('[data-menu-key="find"]');
    if (item === null) throw new Error("no menu item");
    await press(item);
    expect(container.querySelector(".note-menu")).toBeNull();
    act(() => {
      container
        .querySelector(".cm-content")
        ?.dispatchEvent(
          new KeyboardEvent("keydown", { key: "F3", bubbles: true, cancelable: true }),
        );
    });
    expect(editor.found).toEqual(["find", "next"]);
  });

  it("goes on in its bar when the note changes outside, and through a composition", async () => {
    editor.real = (await vi.importActual<typeof import("./editor")>("./editor")).createNoteEditor;
    await render();
    act(() => {
      container
        .querySelector(".cm-content")
        ?.dispatchEvent(
          new KeyboardEvent("keydown", { key: "F3", bubbles: true, cancelable: true }),
        );
    });
    const query = container.querySelector<HTMLInputElement>(".cm-find input");
    if (query === null) throw new Error("no search bar");
    query.value = "plan";
    query.dispatchEvent(new Event("input", { bubbles: true }));
    const { note, ...rest } = sticky();
    api.read.mockResolvedValue({ ...rest, note: { ...note, text: "Plan\nPlan B", version: V2 } });
    await request("changed");
    expect(container.querySelectorAll(".cm-line")[1]?.textContent).toBe("Plan B");
    expect(container.querySelector(".cm-find input")).toBe(query);
    expect(document.activeElement).toBe(query);
    expect(query.value).toBe("plan");
    expect(container.querySelector(".cm-find-count")?.textContent).toMatch(/^1 \S+ 2$/);
    const escape = (init: KeyboardEventInit) => {
      act(() => {
        query.dispatchEvent(
          new KeyboardEvent("keydown", {
            key: "Escape",
            ...init,
            bubbles: true,
            cancelable: true,
          }),
        );
      });
    };
    escape({ isComposing: true });
    // WebKit tells the end of the composition before the key that ended it.
    escape(ENDED_BEFORE);
    expect(container.querySelector(".cm-find")).not.toBeNull();
    escape({});
    expect(container.querySelector(".cm-find")).toBeNull();
  });
});
