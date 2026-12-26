// @vitest-environment happy-dom
// The chat panel: where the focus goes, what the keys do, the question before a note leaves, what
// a screen reader hears, and the panel without Hangar.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { NextView, StartView } from "./chatApi";
import type { ChatEditor } from "./chatController";
import { ENDED_BEFORE } from "./compositionTesting";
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
    {
      id: "here",
      name: "m",
      source: "Ollama",
      place: "local",
      network: false,
      target: "t",
      provider: "ollama",
      recommended: true,
      efforts: [],
    },
    {
      id: "far",
      name: "Sonnet",
      source: "Claude",
      place: "cloud",
      network: false,
      target: "f",
      provider: "claude",
      recommended: true,
      efforts: ["low", "high", "max"],
    },
  ],
  providers: [
    { id: "ollama", name: "Ollama", place: "local", state: "ready" },
    { id: "claude", name: "Claude", place: "cloud", state: "ready" },
    { id: "lm", name: "LM Studio", place: "local", state: "notRunning" },
  ],
  complete: true,
  chosen: null,
  consents: [],
  efforts: {},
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
const focusText = vi.fn();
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
  focus: focusText,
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

async function ask(question: string, init: KeyboardEventInit = {}) {
  const field = input();
  if (field === null) throw new Error("no input");
  await act(async () => {
    // Past React's own tracking of the field, so the change is noticed.
    Reflect.set(HTMLTextAreaElement.prototype, "value", question, field);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
  await act(async () => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, ...init }));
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

  it.each(["Escape", "the button", "the shortcut"])(
    "gives the focus back to where it was, closed with %s",
    async (way) => {
      const before = document.body.appendChild(document.createElement("input"));
      before.focus();
      await render(true);
      expect(document.activeElement).toBe(input());
      if (way === "Escape") await key({ key: "Escape" }, input() ?? window);
      else if (way === "the shortcut") await shortcut();
      else {
        const close = container.querySelector<HTMLElement>('button[aria-label="Close chat"]');
        await act(async () => {
          close?.focus();
          close?.click();
          await Promise.resolve();
        });
      }
      expect(onOpenChange).toHaveBeenLastCalledWith(false);
      await render(false);
      expect(document.activeElement).toBe(before);
      expect(focusText).not.toHaveBeenCalled();
    },
  );

  it("gives the focus to the text when what had it is gone, or nothing had it", async () => {
    const before = document.body.appendChild(document.createElement("input"));
    before.focus();
    await render(true);
    before.remove();
    await key({ key: "Escape" }, input() ?? window);
    await render(false);
    expect(focusText).toHaveBeenCalledOnce();
    await render(true);
    input()?.focus();
    await key({ key: "Escape" }, input() ?? window);
    await render(false);
    expect(focusText).toHaveBeenCalledTimes(2);
  });

  it("leaves the focus alone when the person is elsewhere as it closes", async () => {
    await render(true);
    const elsewhere = document.body.appendChild(document.createElement("input"));
    elsewhere.focus();
    await shortcut();
    await render(false);
    expect(document.activeElement).toBe(elsewhere);
    expect(focusText).not.toHaveBeenCalled();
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

  it("leaves the keys of a composition to the input method", async () => {
    await render(true);
    // WebKit tells the end of the composition before the key that ended it.
    for (const init of [{ isComposing: true }, ENDED_BEFORE]) {
      await ask("にほん", init);
      await key({ key: "Escape", ...init }, input() ?? window);
    }
    expect(backend.start).not.toHaveBeenCalled();
    expect(onOpenChange).not.toHaveBeenCalled();
    await key({ key: "Escape" }, input() ?? window);
    expect(onOpenChange).toHaveBeenLastCalledWith(false);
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

  const opener = () => container.querySelector<HTMLButtonElement>(".chat-model");
  const picker = () => container.querySelector('[role="dialog"]');
  const row = (name: string) =>
    Array.from(container.querySelectorAll<HTMLButtonElement>(".picker-row")).find(
      (each) => each.querySelector(".picker-name")?.textContent === name,
    );
  const click = async (target: HTMLElement | null | undefined) => {
    await act(async () => {
      target?.click();
      await Promise.resolve();
    });
    await settle();
  };

  it("fills in a suggestion and sends nothing", async () => {
    await render(true);
    await click(button("Make it shorter"));
    expect(input()?.value).toBe(createTranslator("en")("chat.ideaShorterText"));
    expect(document.activeElement).toBe(input());
    expect(backend.start).not.toHaveBeenCalled();
  });

  it("chooses a model and a level by keyboard, and goes on with the question", async () => {
    await render(true);
    await click(opener());
    expect(document.activeElement).toBe(row("m"));
    expect(picker()?.textContent).toContain("LM Studio is not running");
    expect(container.querySelector("fieldset")).toBeNull();
    await key({ key: "ArrowDown" }, document.activeElement ?? window);
    expect(document.activeElement).toBe(row("Sonnet"));
    await click(row("Sonnet"));
    const levels = Array.from(container.querySelectorAll(".effort-step"));
    expect(levels.map((each) => each.textContent)).toEqual(["Default", "Low", "High", "Maximum"]);
    expect(levels[0]?.querySelector("input")?.checked).toBe(true);
    await click(levels[2]?.querySelector("input"));
    await click(button("Done"));
    expect(picker()).toBeNull();
    expect(document.activeElement).toBe(input());
    expect(opener()?.textContent).toBe("Sonnet· internet· High");
  });

  it("closes the models first on Escape, with the focus back on their button", async () => {
    await render(true);
    await click(opener());
    await key({ key: "Escape" }, document.activeElement ?? window);
    expect(picker()).toBeNull();
    expect(document.activeElement).toBe(opener());
    expect(onOpenChange).not.toHaveBeenCalled();
  });

  it("keeps the focus where it is when a provider appears, and catches it when one goes", async () => {
    let answer: (view: unknown) => void = () => undefined;
    const lists = () => {
      backend.models.mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    };
    const give = (view: unknown) =>
      act(async () => {
        answer(view);
        await Promise.resolve();
      });
    await render(true);
    lists();
    await click(opener());
    row("Sonnet")?.focus();
    const lm = { ...LIST.models[0], id: "lm", name: "phi", source: "LM Studio", provider: "lm" };
    await give({ ...LIST, models: [...LIST.models, lm] });
    expect(row("phi")).toBeDefined();
    expect(document.activeElement).toBe(row("Sonnet"));
    await click(button("Done"));
    lists();
    await click(opener());
    row("Sonnet")?.focus();
    await give({ ...LIST, models: LIST.models.slice(0, 1) });
    expect(row("Sonnet")).toBeUndefined();
    expect(document.activeElement).toBe(picker());
  });

  it("closes the models and stops reading them while the note is rolled up", async () => {
    await render(true);
    await click(opener());
    await render(true, true);
    expect(picker()).toBeNull();
    backend.models.mockClear();
    vi.useFakeTimers();
    try {
      await act(() => vi.advanceTimersByTimeAsync(60_000));
      expect(backend.models).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
    await render(true, false);
    expect(backend.models).toHaveBeenCalledTimes(1);
    expect(picker()).toBeNull();
    expect(document.activeElement).toBe(input());
  });

  it("stops reading the open list while its window is hidden", async () => {
    await render(true);
    await click(opener());
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    vi.useFakeTimers();
    try {
      document.dispatchEvent(new Event("visibilitychange"));
      backend.models.mockClear();
      await act(() => vi.advanceTimersByTimeAsync(60_000));
      expect(backend.models).not.toHaveBeenCalled();
      hidden.mockReturnValue(false);
      document.dispatchEvent(new Event("visibilitychange"));
      await act(() => vi.advanceTimersByTimeAsync(1_000));
      expect(backend.models).toHaveBeenCalledTimes(1);
      expect(picker()).not.toBeNull();
    } finally {
      vi.useRealTimers();
      hidden.mockRestore();
    }
  });

  it("leads from the open list to the notice once Hangar is gone", async () => {
    await render(true);
    backend.models.mockResolvedValue({ status: "unavailable", reason: "unreachable" });
    vi.useFakeTimers();
    try {
      await act(async () => {
        opener()?.click();
        await vi.advanceTimersByTimeAsync(1_000);
      });
      expect(document.activeElement).toBe(row("m"));
      await act(() => vi.advanceTimersByTimeAsync(2_000));
    } finally {
      vi.useRealTimers();
    }
    expect(picker()).toBeNull();
    expect(document.activeElement).toBe(button("Start Hangar")?.closest('[role="group"]'));
  });

  it("never puts the focus on Start Hangar when Hangar is missing from the start", async () => {
    backend.startHangar.mockClear();
    backend.models.mockResolvedValue({ status: "unavailable", reason: "unreachable" });
    await render(true);
    const start = button("Start Hangar");
    expect(start).toBeDefined();
    expect(document.activeElement).toBe(start?.closest('[role="group"]'));
    expect(document.activeElement?.getAttribute("aria-label")).toBeTruthy();
    expect(backend.startHangar).not.toHaveBeenCalled();
  });

  it.each([
    ["Cancel", "idle"],
    ["Send", "a proposal"],
  ])("puts the focus back in the question after %s", async (name) => {
    backend.start.mockResolvedValueOnce({
      status: "consent",
      key: "cloud:OpenAI",
      source: "OpenAI",
      network: false,
    });
    await render(true);
    await ask("Change it");
    const pressed = button(name);
    pressed?.focus();
    // As in a sticky note: the field is out of sight until the question is gone.
    const seen: (boolean | null)[] = [];
    input()?.addEventListener("focus", () => {
      seen.push(container.querySelector('[role="alertdialog"]') === null);
    });
    await click(pressed);
    expect(seen[0]).toBe(true);
    expect(seen).not.toContain(false);
    expect(document.activeElement).toBe(input());
  });

  it("says on the button when a text leaves this computer", async () => {
    const [here, far] = LIST.models;
    const named = () => opener()?.querySelector(".chat-model-place")?.textContent;
    await render(true);
    expect(named()).toBeUndefined();
    act(() => {
      root.unmount();
    });
    root = createRoot(container);
    backend.models.mockResolvedValue({ ...LIST, chosen: "far" });
    await render(true);
    expect(named()).toBe("· internet");
    expect(opener()?.getAttribute("aria-label")).toBe("Choose model, Sonnet, internet");
    act(() => {
      root.unmount();
    });
    root = createRoot(container);
    const away = { ...here, network: true };
    backend.models.mockResolvedValue({ ...LIST, models: [away, far], chosen: "here" });
    await render(true);
    expect(named()).toBe("· other PC");
  });

  it("keeps names from outside apart in a sentence", async () => {
    backend.start.mockResolvedValue({
      status: "consent",
      key: "cloud:שלום",
      source: "שלום",
      network: false,
    });
    await render(true);
    await ask("Change it");
    const text = container.querySelector("[role='alertdialog'] > p");
    expect(text?.querySelector("bdi")?.textContent).toBe("שלום");
    expect(text?.textContent).toContain("go to שלום. Send them? Your consent");
  });

  it("offers a shared note only models on this computer", async () => {
    await render(true, false, true, true);
    await click(opener());
    expect(row("Sonnet")).toBeUndefined();
    expect(picker()?.textContent).toContain(createTranslator("en")("chat.teamOnly"));
  });

  it("names the providers that are not ready when there is no model", async () => {
    backend.models.mockResolvedValue({ ...LIST, models: [] });
    await render(true);
    expect(container.querySelector(".chat-body")?.textContent).toContain(
      "LM Studio is not running",
    );
    expect(container.querySelector(".chat-idea")).toBeNull();
  });

  it("says that only the selection is asked about", async () => {
    await render(true);
    expect(container.textContent).toContain(
      "Changes only the selected text. The AI reads the whole note.",
    );
    button("Clear")?.click();
    expect(unselect).toHaveBeenCalled();
  });
});
