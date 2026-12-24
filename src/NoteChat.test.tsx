// @vitest-environment happy-dom
// The chat panel: where the focus goes, what the keys do, the question before a note leaves, what
// a screen reader hears, and the panel without Hangar.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { NextView, StartView } from "./chatApi";
import type { ChatEditor } from "./chatController";
import { createTranslator, I18nContext } from "./i18n";
import { NoteChat } from "./NoteChat";

const backend = vi.hoisted(() => ({
  models: vi.fn(),
  start: vi.fn(),
  next: vi.fn(),
  cancel: vi.fn(() => Promise.resolve()),
  consent: vi.fn(() => Promise.resolve()),
  startHangar: vi.fn(() => Promise.resolve()),
}));
vi.mock("./chatApi", () => ({ chatBackend: backend }));

const LIST = {
  status: "ok",
  models: [
    { id: "here", name: "m", source: "Ollama", place: "local", network: false, target: "t" },
  ],
  complete: true,
  chosen: null,
  consents: [],
};
const DONE: NextView = {
  state: "done",
  end: "finished",
  code: null,
  reply: "Done.",
  text: "new",
  incomplete: false,
  unchanged: false,
  nothing: null,
  lost: {
    images: 1,
    links: 0,
    tasks: 0,
    ticks: 0,
    code: 0,
    shrunk: false,
    added: ["https://example.org"],
    more: 0,
  },
};

const unselect = vi.fn();
const editor: ChatEditor = {
  chatBegin: () => ({ text: "old", selection: null }),
  chatShow: () => undefined,
  chatKeep: () => true,
  chatEnd: () => undefined,
  chatWatch: (listener) => {
    listener({ length: 3, selected: true });
    return () => undefined;
  },
  chatUnselect: unselect,
  pendingImages: () => null,
  chatWritable: () => true,
};
const host = { editor: () => editor, flush: () => Promise.resolve(true), note: () => null };

let root: Root;
let container: HTMLElement;
const onOpenChange = vi.fn();

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  backend.models.mockResolvedValue(LIST);
  backend.start.mockResolvedValue({ status: "started" });
  backend.next.mockResolvedValue(DONE);
  container = document.body.appendChild(document.createElement("div"));
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => {
    root.unmount();
    await Promise.resolve();
  });
  document.body.innerHTML = "";
  vi.clearAllMocks();
});

const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 10));
  });

async function render(open: boolean, hidden = false, offered = true, shared = false) {
  await act(async () => {
    root.render(
      <I18nContext.Provider value={createTranslator("en")}>
        <NoteChat
          host={host}
          shared={shared}
          offered={offered}
          open={open}
          hidden={hidden}
          onOpenChange={onOpenChange}
        />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

const input = () => container.querySelector("textarea");
const button = (name: string) =>
  Array.from(container.querySelectorAll("button")).find((each) => each.textContent === name);
const status = () => container.querySelector('[role="status"]')?.textContent ?? "";

async function ask(question: string) {
  const field = input();
  if (field === null) throw new Error("no input");
  await act(async () => {
    // Past React's own tracking of the field, so the change is noticed.
    Reflect.set(HTMLTextAreaElement.prototype, "value", question, field);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
  await act(async () => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await Promise.resolve();
  });
  await settle();
}

const key = (init: KeyboardEventInit, target: EventTarget = window) =>
  act(async () => {
    target.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, ...init }));
    await Promise.resolve();
  });
const shortcut = () => key({ key: "A", code: "KeyA", ctrlKey: true, shiftKey: true });

describe("the chat panel", () => {
  it("puts the focus in the question and never on Keep", async () => {
    await render(true);
    expect(document.activeElement).toBe(input());
    await ask("Change it");
    expect(button("Keep")).toBeDefined();
    expect(document.activeElement).toBe(input());
  });

  it("leaves the focus where the person put it meanwhile", async () => {
    let answer: (view: NextView) => void = () => undefined;
    backend.next.mockReturnValue(new Promise<NextView>((resolve) => (answer = resolve)));
    await render(true);
    await ask("Change it");
    const elsewhere = document.body.appendChild(document.createElement("input"));
    elsewhere.focus();
    await act(async () => {
      answer(DONE);
      await Promise.resolve();
    });
    await settle();
    expect(document.activeElement).toBe(elsewhere);
  });

  it("says what a proposal loses and adds, before it is kept", async () => {
    await render(true);
    await ask("Change it");
    for (const words of ["images: 1", "Changed places: 1", "https://example.org", "Done."]) {
      expect(status().toLowerCase()).toContain(words.toLowerCase());
    }
  });

  it("stays while a proposal waits, however it is closed", async () => {
    await render(true);
    await ask("Change it");
    await key({ key: "Escape" }, input() ?? window);
    expect(onOpenChange).not.toHaveBeenCalled();
    await render(false);
    expect(button("Keep")).toBeDefined();
    expect(container.textContent).toContain("Keep or discard the proposal first.");
    await render(false, true);
    expect(container.querySelector("section")?.hidden).toBe(true);
    await act(async () => {
      button("Discard")?.click();
      await Promise.resolve();
    });
    expect(container.querySelector("section")).toBeNull();
  });

  it("takes its key, but not behind a dialog", async () => {
    await render(false);
    await shortcut();
    expect(onOpenChange).toHaveBeenLastCalledWith(true);
    onOpenChange.mockClear();
    const dialog = document.body.appendChild(document.createElement("div"));
    dialog.setAttribute("aria-modal", "true");
    await shortcut();
    expect(onOpenChange).not.toHaveBeenCalled();
  });

  it("asks before a note leaves, with the focus on the question", async () => {
    backend.start.mockResolvedValue({
      status: "consent",
      key: "cloud:OpenAI",
      source: "OpenAI",
      network: false,
    });
    await render(true);
    await ask("Change it");
    const dialog = container.querySelector('[role="alertdialog"]');
    expect(document.activeElement).toBe(dialog);
    expect(dialog?.textContent).toContain("OpenAI");
    expect(dialog?.textContent).toContain("all private notes");
    await key({ key: "Escape" }, dialog ?? window);
    expect(backend.consent).not.toHaveBeenCalled();
    expect(container.querySelector('[role="alertdialog"]')).toBeNull();
  });

  it("says once that Hangar is missing and offers to start it", async () => {
    backend.models.mockResolvedValue({ status: "unavailable", reason: "unreachable" });
    await render(true);
    expect(input()).toBeNull();
    const sentence = createTranslator("en")("chat.needsHangar");
    expect(container.textContent.split(sentence)).toHaveLength(2);
    await act(async () => {
      button("Start Hangar")?.click();
      await Promise.resolve();
    });
    expect(backend.startHangar).toHaveBeenCalled();
  });

  describe.each([
    ["a private note", false],
    ["a shared note", true],
  ])("when %s no longer offers the chat", (_name, shared) => {
    it.each([
      ["a run", () => new Promise<NextView>(() => undefined), "Stop"],
      ["a proposal", () => Promise.resolve(DONE), "Keep"],
    ])("keeps %s in sight", async (_what, next, action) => {
      backend.next.mockImplementation(next);
      await render(true, false, true, shared);
      await ask("Change it");
      await render(true, false, false, shared);
      expect(button(action)).toBeDefined();
      expect(backend.cancel).not.toHaveBeenCalled();
    });

    it("keeps the question about consent in sight", async () => {
      const consent: StartView = {
        status: "consent",
        key: "cloud:OpenAI",
        source: "OpenAI",
        network: false,
      };
      backend.start.mockResolvedValue(consent);
      await render(true, false, true, shared);
      await ask("Change it");
      await render(true, false, false, shared);
      expect(container.querySelector('[role="alertdialog"]')).not.toBeNull();
    });

    it("says that Keep did not work and leaves the proposal to be read", async () => {
      const keep = vi.spyOn(editor, "chatKeep").mockReturnValue(false);
      await render(true, false, true, shared);
      await ask("Change it");
      await render(true, false, false, shared);
      await act(async () => {
        button("Keep")?.click();
        await Promise.resolve();
      });
      expect(container.textContent).toContain(createTranslator("en")("chat.keepFailed"));
      expect(button("Keep")).toBeDefined();
      keep.mockRestore();
    });
  });

  it("is not there, nor its key, while nothing is offered and nothing waits", async () => {
    await render(true, false, false);
    expect(container.querySelector("section")).toBeNull();
    await shortcut();
    expect(onOpenChange).not.toHaveBeenCalled();
  });

  it("takes the focus back from Stop when the run ends", async () => {
    let answer: (view: NextView) => void = () => undefined;
    backend.next.mockReturnValue(new Promise<NextView>((resolve) => (answer = resolve)));
    await render(true);
    await ask("Change it");
    button("Stop")?.focus();
    expect(document.activeElement).toBe(button("Stop"));
    await act(async () => {
      answer(DONE);
      await Promise.resolve();
    });
    await settle();
    expect(document.activeElement).toBe(input());
  });

  it("locks both buttons of the question while the agreement is noted", async () => {
    backend.start.mockResolvedValue({
      status: "consent",
      key: "cloud:OpenAI",
      source: "OpenAI",
      network: false,
    });
    backend.consent.mockReturnValueOnce(new Promise(() => undefined));
    await render(true);
    await ask("Change it");
    await act(async () => {
      button("Send")?.click();
      await Promise.resolve();
    });
    expect(button("Send")?.disabled).toBe(true);
    expect(button("Cancel")?.disabled).toBe(true);
  });

  it("keeps Stop while a run goes on and Hangar stops answering for the models", async () => {
    backend.models.mockResolvedValueOnce({ ...LIST, complete: false });
    backend.models.mockResolvedValue({ status: "unavailable", reason: "unreachable" });
    backend.next.mockReturnValue(new Promise<NextView>(() => undefined));
    await render(true);
    await ask("Change it");
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 2_100));
    });
    expect(container.textContent).toContain(createTranslator("en")("chat.needsHangar"));
    expect(button("Stop")).toBeDefined();
  });

  it("names how many more links there are", async () => {
    backend.next.mockResolvedValue({ ...DONE, lost: { ...DONE.lost, more: 3 } });
    await render(true);
    await ask("Change it");
    expect(container.textContent).toContain(createTranslator("en")("chat.moreLinks", { count: 3 }));
  });

  it("says that only the selection is asked about", async () => {
    await render(true);
    expect(container.textContent).toContain("Only the selected text");
    button("Clear")?.click();
    expect(unselect).toHaveBeenCalled();
  });
});
