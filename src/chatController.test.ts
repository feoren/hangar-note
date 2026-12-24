// @vitest-environment happy-dom
// The chat against the real editor: the note's text stays as it is until the person keeps the
// proposal, whatever happens meanwhile.
import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { ChatBackend, ModelsView, NextView, StartView } from "./chatApi";
import { createChatController } from "./chatController";
import { chatPreview } from "./editorChat";
import { createNoteEditor, type NoteEditor } from "./editor";

const NOTE = "# Friday\n\nSend the offer, book a room.";
const PROPOSED = "# Friday\n\n- [ ] Send the offer\n- [ ] Book a room";
const NOTHING_LOST = {
  images: 0,
  links: 0,
  tasks: 0,
  ticks: 0,
  code: 0,
  shrunk: false,
  added: [],
  more: 0,
};

const writing = (text: string): NextView => ({
  state: "writing",
  reply: "",
  text,
  thinking: false,
});
const done = (more: Partial<Extract<NextView, { state: "done" }>> = {}): NextView => ({
  state: "done",
  end: "finished",
  code: null,
  reply: "Two tasks.",
  text: PROPOSED,
  incomplete: false,
  unchanged: false,
  nothing: null,
  lost: NOTHING_LOST,
  ...more,
});

const models: Extract<ModelsView, { status: "ok" }> = {
  status: "ok",
  models: [
    { id: "here", name: "m", source: "Ollama", place: "local", network: false, target: "t-here" },
    { id: "far", name: "f", source: "OpenAI", place: "cloud", network: false, target: "t-far" },
  ],
  complete: true,
  chosen: null,
  consents: [],
};

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const each of cleanup) each();
  cleanup = [];
  document.body.innerHTML = "";
});

function setup(options: { starts?: StartView[]; pieces?: NextView[]; saved?: boolean } = {}) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const onChange = vi.fn();
  const editor: NoteEditor = createNoteEditor(parent, {
    text: NOTE,
    label: "Note",
    placeholder: "",
    taskLabel: "Task",
    onChange,
    onFocus: () => undefined,
  });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (view === null) throw new Error("no view");
  cleanup.push(() => {
    editor.destroy();
  });
  const starts = options.starts ?? [];
  const pieces = options.pieces ?? [];
  let closed = false;
  /** Waits until the test adds a piece. */
  const next = async (): Promise<NextView> => {
    while (!closed) {
      const piece = pieces.shift();
      if (piece) return piece;
      await new Promise((resolve) => setTimeout(resolve, 1));
    }
    return { state: "gone" };
  };
  const backend = {
    models: vi.fn<ChatBackend["models"]>(() => Promise.resolve(models)),
    start: vi.fn<ChatBackend["start"]>(() =>
      Promise.resolve(starts.shift() ?? { status: "started" }),
    ),
    next: vi.fn(next),
    cancel: vi.fn(() => Promise.resolve()),
    consent: vi.fn(() => Promise.resolve()),
    startHangar: vi.fn(() => Promise.resolve()),
  };
  const controller = createChatController(
    {
      editor: () => editor,
      flush: () => Promise.resolve(options.saved ?? true),
      note: () => null,
    },
    backend,
    { shared: false, pause: 0 },
  );
  cleanup.push(() => {
    closed = true;
    controller.close();
  });
  controller.watch();
  controller.choose("here");
  // The list is there once the panel is open for a moment.
  const ready = vi.waitFor(() => {
    expect(controller.get().models).not.toBeNull();
  });
  const doc = () => view.state.doc.toString();
  const phase = () => controller.get().phase.kind;
  const until = (kind: string) =>
    vi.waitFor(() => {
      expect(phase()).toBe(kind);
    });
  const shown = () =>
    vi.waitFor(() => {
      expect(parent.querySelector(".cm-ai-added")).not.toBeNull();
    });
  return {
    ready,
    controller,
    backend,
    editor,
    view,
    parent,
    onChange,
    pieces,
    doc,
    phase,
    until,
    shown,
  };
}

describe("a proposal", () => {
  it("leaves the note alone and locked until it is kept, then is one undo step", async () => {
    const s = setup();
    await s.ready;
    await s.controller.send("Make tasks");
    s.pieces.push(writing("# Friday\n\n- [ ] Send"));
    await s.shown();
    expect(s.doc()).toBe(NOTE);
    expect(s.view.state.readOnly).toBe(true);
    s.editor.setReadOnly(false);
    expect(s.view.state.readOnly).toBe(true);
    s.editor.format("task");
    s.pieces.push(done());
    await s.until("proposal");
    expect(s.doc()).toBe(NOTE);
    expect(s.onChange).not.toHaveBeenCalled();
    s.controller.keep();
    expect(s.doc()).toBe(PROPOSED);
    expect(s.onChange).toHaveBeenLastCalledWith(PROPOSED);
    expect(s.view.state.readOnly).toBe(false);
    undo(s.view);
    expect(s.doc()).toBe(NOTE);
  });

  it("is taken back without a trace", async () => {
    const s = setup({ pieces: [done()] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("proposal");
    s.controller.discard();
    expect(s.doc()).toBe(NOTE);
    expect(s.parent.querySelector(".cm-ai-added, .cm-ai-removed")).toBeNull();
    expect(s.onChange).not.toHaveBeenCalled();
    expect(s.view.state.readOnly).toBe(false);
  });

  const changes: [string, (editor: NoteEditor) => void, string][] = [
    [
      "a change from outside",
      (editor) => {
        editor.update("changed elsewhere");
      },
      "changed elsewhere",
    ],
    [
      "another note in the editor",
      (editor) => {
        editor.load("another note");
      },
      "another note",
    ],
  ];

  it.each(changes)("is dropped by %s while it waits", async (_name, change, after) => {
    const s = setup({ pieces: [done()] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("proposal");
    change(s.editor);
    expect(s.phase()).toBe("idle");
    s.controller.keep();
    expect(s.doc()).toBe(after);
    expect(s.controller.get().problem?.key).toBe("chat.dropped");
    expect(s.backend.cancel).not.toHaveBeenCalled();
  });

  it.each(changes)("is dropped by %s while the AI writes", async (_name, change, after) => {
    const s = setup({ pieces: [writing("half")] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.shown();
    change(s.editor);
    expect(s.phase()).toBe("idle");
    expect(s.doc()).toBe(after);
    expect(s.backend.cancel).toHaveBeenCalledTimes(1);
  });

  it("goes with the editor", async () => {
    const s = setup();
    await s.ready;
    await s.controller.send("Make tasks");
    s.editor.destroy();
    expect(s.phase()).toBe("idle");
    expect(s.backend.cancel).toHaveBeenCalled();
  });

  it("goes with the closed panel, and the run with it", async () => {
    const s = setup({ pieces: [writing("half")] });
    await s.ready;
    await s.controller.send("Make tasks");
    s.controller.close();
    expect(s.backend.cancel).toHaveBeenCalled();
    expect(s.doc()).toBe(NOTE);
    expect(s.view.state.readOnly).toBe(false);
  });

  const ends: [string, NextView | null][] = [
    ["Stop", null],
    ["Hangar gone", { state: "lost" }],
    ["the length limit", done({ end: "length", text: null })],
    ["a failed run", done({ end: "failed", code: "provider", text: null })],
  ];

  it.each(ends)("never keeps half a text: %s", async (_name, last) => {
    const s = setup({ pieces: [writing("half")] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.shown();
    if (last === null) s.controller.stop();
    else s.pieces.push(last);
    await s.until("idle");
    expect(s.doc()).toBe(NOTE);
    expect(s.parent.querySelector(".cm-ai-added")).toBeNull();
    expect(s.view.state.readOnly).toBe(false);
    expect(s.controller.get().entries[0]?.status).not.toBeNull();
  });

  it("says that an answer that failed halfway is incomplete", async () => {
    const s = setup({
      pieces: [writing("half"), done({ end: "failed", code: "provider", text: null })],
    });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("idle");
    expect(s.controller.get().entries[0]).toMatchObject({ cut: true });
    expect(s.doc()).toBe(NOTE);
  });

  it("is refined by a follow-up, and survives a stopped one", async () => {
    const s = setup({ pieces: [done()] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("proposal");
    await s.controller.send("Shorter");
    expect(s.backend.start.mock.calls[1]?.[2]).toMatchObject({ text: NOTE, draft: PROPOSED });
    s.controller.stop();
    expect(s.phase()).toBe("proposal");
    s.controller.keep();
    expect(s.doc()).toBe(PROPOSED);
  });
});

describe("before anything is sent", () => {
  it("sends nothing for a note that is not saved", async () => {
    const s = setup({ saved: false });
    await s.ready;
    await s.controller.send("Make tasks");
    expect(s.backend.start).not.toHaveBeenCalled();
    expect(s.controller.get().problem?.key).toBe("chat.notSaved");
    expect(s.view.state.readOnly).toBe(false);
  });

  it("asks before the note leaves this computer", async () => {
    const consent: StartView = {
      status: "consent",
      key: "cloud:OpenAI",
      source: "OpenAI",
      network: false,
    };
    const s = setup({ starts: [consent, consent] });
    await s.ready;
    await s.controller.send("Make tasks");
    expect(s.phase()).toBe("consent");
    s.controller.decline();
    expect(s.backend.consent).not.toHaveBeenCalled();
    expect(s.backend.start).toHaveBeenCalledTimes(1);
    await s.controller.send("Make tasks");
    await s.controller.agree();
    expect(s.backend.consent).toHaveBeenCalledWith("cloud:OpenAI");
    expect(s.backend.start).toHaveBeenCalledTimes(3);
    expect(s.phase()).toBe("writing");
  });

  it("warns when a model may cut a long note unnoticed", async () => {
    const s = setup();
    await s.ready;
    s.backend.models.mockResolvedValue({
      ...models,
      models: models.models.map((each) => ({ ...each, lengthChecked: false })),
    });
    s.editor.load("x".repeat(9_000));
    s.controller.watch();
    await vi.waitFor(() => {
      expect(s.backend.models).toHaveBeenCalledTimes(2);
    });
    await new Promise((resolve) => setTimeout(resolve, 5));
    await s.controller.send("Make tasks");
    expect(s.controller.get().unchecked).toBe(true);
  });

  it("does not try again on its own when Hangar is busy", async () => {
    const s = setup({ starts: [{ status: "busy", retryMs: 10 }] });
    await s.ready;
    await s.controller.send("Make tasks");
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(s.backend.start).toHaveBeenCalledTimes(1);
    expect(s.phase()).toBe("idle");
  });
});

describe("marks, destinations and entries", () => {
  it("sends the shown destination under a mark that counts up, and stops by it", async () => {
    const s = setup({ pieces: [done()] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("proposal");
    await s.controller.send("Shorter");
    s.controller.stop();
    const [first, second] = s.backend.start.mock.calls;
    expect(first?.[2].target).toBe("t-here");
    expect(second?.[0]).toBeGreaterThan(first?.[0] ?? Infinity);
    expect(s.backend.cancel).toHaveBeenLastCalledWith(second?.[0]);
  });

  it("reads the list again when the destination changed", async () => {
    const s = setup({ starts: [{ status: "modelChanged" }] });
    await s.ready;
    await s.controller.send("Make tasks");
    expect(s.controller.get().problem?.key).toBe("chat.modelChanged");
    await vi.waitFor(() => {
      expect(s.backend.models).toHaveBeenCalledTimes(2);
    });
  });

  it("closes the open proposal when the answer is the note as it is", async () => {
    const s = setup({ pieces: [done()] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("proposal");
    s.pieces.push(done({ text: null, unchanged: true }));
    await s.controller.send("Undo that");
    await s.until("idle");
    expect(s.view.state.readOnly).toBe(false);
    expect(s.doc()).toBe(NOTE);
    expect(s.controller.get().entries[0]?.outcome).toBe("discarded");
  });

  it("never takes a model elsewhere after the one in use went", async () => {
    const s = setup();
    await s.ready;
    // Chosen earlier, not the one in use now; after the one in use went, no list picks it.
    const list = { ...models, models: models.models.slice(1), chosen: "far" };
    s.backend.models.mockResolvedValue(list);
    for (let asked = 0; asked < 2; asked += 1) {
      s.controller.watch();
      await vi.waitFor(() => {
        expect(s.controller.get().models).toBe(list);
      });
      await Promise.resolve();
      expect(s.controller.get().modelId).toBeNull();
    }
  });

  it("drops the sentence about Hangar once Hangar answers", async () => {
    const s = setup({ starts: [{ status: "unavailable", reason: "unreachable" }] });
    await s.ready;
    s.backend.models.mockResolvedValueOnce({ status: "unavailable", reason: "unreachable" });
    await s.controller.send("Make tasks");
    expect(s.controller.get().problem?.key).toBe("chat.needsHangar");
    s.controller.watch();
    await vi.waitFor(() => {
      expect(s.controller.get().models).toBe(models);
      expect(s.controller.get().problem).toBeNull();
    });
  });

  it("changes only the entry of the running run", async () => {
    const s = setup({ pieces: [done({ text: null })] });
    await s.ready;
    await s.controller.send("A question");
    await s.until("idle");
    void s.controller.send("Another");
    s.editor.load("another note");
    expect(s.controller.get().entries[0]).toMatchObject({ status: null, outcome: null });
  });

  it("keeps the history with its destination and says so before consent", async () => {
    const s = setup({
      pieces: [done({ text: null })],
      starts: [
        { status: "started" },
        { status: "consent", key: "cloud:OpenAI", source: "OpenAI", network: false },
      ],
    });
    await s.ready;
    await s.controller.send("A question");
    await s.until("idle");
    s.controller.choose("far");
    await s.controller.send("And there?");
    expect(s.backend.start.mock.calls[1]?.[2].history).toEqual([]);
    expect(s.controller.get().phase).toMatchObject({ kind: "consent", history: false });
  });

  it("says to choose a model first", async () => {
    const s = setup();
    await s.ready;
    s.controller.choose("gone");
    await s.controller.send("Make tasks");
    expect(s.controller.get().problem?.key).toBe("chat.chooseFirst");
    expect(s.backend.start).not.toHaveBeenCalled();
  });
});

describe("beside dictation", () => {
  it.each([
    ["while the AI writes", [writing("half")], "writing"],
    ["while a proposal waits", [done()], "proposal"],
  ])("refuses a dictated text %s, so the window keeps it", async (_name, pieces, kind) => {
    const s = setup({ pieces });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until(kind);
    expect(s.editor.dictate("spoken")).toBe(false);
    expect(s.doc()).toBe(NOTE);
    expect(s.phase()).toBe(kind);
  });

  it("asks about the note as dictated, when the text came before the consent", async () => {
    const s = setup({
      starts: [{ status: "consent", key: "cloud:OpenAI", source: "OpenAI", network: false }],
    });
    await s.ready;
    await s.controller.send("Make tasks");
    expect(s.editor.dictate("spoken")).toBe(true);
    const dictated = s.doc();
    await s.controller.agree();
    expect(s.view.state.field(chatPreview)?.base).toBe(dictated);
  });
});

describe("who watches the note", () => {
  it("hears a later selection, its end and a text that grew", async () => {
    const s = setup();
    await s.ready;
    const seen: { length: number; selected: boolean }[] = [];
    cleanup.push(s.controller.watchNote((note) => seen.push(note)));
    s.view.dispatch({ selection: { anchor: 0, head: 3 } });
    expect(seen.at(-1)).toEqual({ length: NOTE.length, selected: true });
    s.view.dispatch({ selection: { anchor: 0 } });
    expect(seen.at(-1)).toEqual({ length: NOTE.length, selected: false });
    s.view.dispatch({ changes: { from: 0, insert: "x".repeat(9_000) } });
    expect(seen.at(-1)).toEqual({ length: NOTE.length + 9_000, selected: false });
    s.editor.load("short");
    expect(seen.at(-1)).toEqual({ length: 5, selected: false });
  });
});

describe("twice and out of order", () => {
  it("sends the question once when Send is pressed twice", async () => {
    const s = setup({
      starts: [{ status: "consent", key: "cloud:OpenAI", source: "OpenAI", network: false }],
    });
    await s.ready;
    await s.controller.send("Make tasks");
    await Promise.all([s.controller.agree(), s.controller.agree()]);
    expect(s.backend.consent).toHaveBeenCalledTimes(1);
    expect(s.backend.start).toHaveBeenCalledTimes(2);
    expect(s.controller.get().problem).toBeNull();
  });

  it("sends nothing when the question was declined while the agreement was noted", async () => {
    const s = setup({
      starts: [{ status: "consent", key: "cloud:OpenAI", source: "OpenAI", network: false }],
    });
    await s.ready;
    await s.controller.send("Make tasks");
    const agreed = s.controller.agree();
    s.controller.decline();
    await agreed;
    expect(s.backend.start).toHaveBeenCalledTimes(1);
  });

  const ask: StartView = {
    status: "consent",
    key: "cloud:OpenAI",
    source: "OpenAI",
    network: false,
  };
  const elsewhere: ModelsView = {
    ...models,
    models: models.models.map((model) => ({ ...model, target: `${model.target}-moved` })),
  };

  it("closes the question about one model when another is chosen", async () => {
    const s = setup({ starts: [ask] });
    await s.ready;
    await s.controller.send("Make tasks");
    s.controller.choose("far");
    expect(s.phase()).toBe("idle");
    expect(await s.controller.agree()).toBe(false);
    expect(s.backend.consent).not.toHaveBeenCalled();
    expect(s.backend.start).toHaveBeenCalledTimes(1);
  });

  it("sends nothing when the model now goes elsewhere than the question said", async () => {
    const s = setup({ starts: [ask] });
    await s.ready;
    await s.controller.send("Make tasks");
    s.backend.models.mockResolvedValue(elsewhere);
    s.controller.watch();
    await vi.waitFor(() => {
      expect(s.controller.get().models).toEqual(elsewhere);
    });
    expect(await s.controller.agree()).toBe(false);
    expect(s.backend.consent).not.toHaveBeenCalled();
    expect(s.backend.start).toHaveBeenCalledTimes(1);
    expect(s.phase()).toBe("idle");
    expect(s.controller.get().problem?.key).toBe("chat.modelChanged");
  });

  it("sends nothing when the model moves while the agreement is noted", async () => {
    const s = setup({ starts: [ask] });
    await s.ready;
    await s.controller.send("Make tasks");
    let noted = () => {};
    s.backend.consent.mockImplementation(() => new Promise<void>((resolve) => (noted = resolve)));
    const agreed = s.controller.agree();
    s.backend.models.mockResolvedValue(elsewhere);
    s.controller.watch();
    await vi.waitFor(() => {
      expect(s.controller.get().models).toEqual(elsewhere);
    });
    noted();
    expect(await agreed).toBe(false);
    expect(s.backend.start).toHaveBeenCalledTimes(1);
  });

  it("drops an overtaken list of models and keeps one timer", async () => {
    const s = setup();
    await s.ready;
    vi.useFakeTimers();
    try {
      const answers: ((view: ModelsView) => void)[] = [];
      s.backend.models.mockImplementation(
        () => new Promise<ModelsView>((resolve) => answers.push(resolve)),
      );
      s.controller.watch();
      s.controller.watch();
      const unfinished: ModelsView = { ...models, complete: false };
      answers[1]?.(unfinished);
      answers[0]?.({ status: "unavailable", reason: "refused" });
      await vi.advanceTimersByTimeAsync(0);
      expect(s.controller.get().models?.status).toBe("ok");
      expect(vi.getTimerCount()).toBe(1);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("a note that became read only", () => {
  it("sends no follow-up and keeps the proposal", async () => {
    const s = setup({ pieces: [done()] });
    await s.ready;
    await s.controller.send("Make tasks");
    await s.until("proposal");
    s.editor.setReadOnly(true);
    expect(await s.controller.send("Shorter")).toBe(false);
    expect(s.backend.start).toHaveBeenCalledTimes(1);
    expect(s.phase()).toBe("proposal");
    expect(s.controller.get().problem?.key).toBe("chat.readOnly");
  });
});

describe("an image on its way into the note", () => {
  it.each([
    ["is in the note too when pasted during the wait", "nothing"],
    ["is not waited for after Stop", "stop"],
    ["is not waited for after closing", "close"],
  ] as const)("a second one %s", async (_name, then) => {
    const s = setup();
    await s.ready;
    const stored: (() => void)[] = [];
    const image = () => new Promise<void>((resolve) => stored.push(resolve));
    vi.spyOn(s.editor, "pendingImages").mockReturnValueOnce(image()).mockReturnValueOnce(image());
    const sent = s.controller.send("Make tasks");
    stored[0]?.();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(s.view.state.readOnly).toBe(false);
    expect(s.backend.start).not.toHaveBeenCalled();
    if (then === "stop") s.controller.stop();
    if (then === "close") s.controller.close();
    stored[1]?.();
    expect(await sent).toBe(then === "nothing");
    expect(s.backend.start).toHaveBeenCalledTimes(then === "nothing" ? 1 : 0);
    expect(s.view.state.readOnly).toBe(then === "nothing");
  });

  it("is in the note before the question locks it", async () => {
    const s = setup();
    await s.ready;
    let stored: () => void = () => undefined;
    vi.spyOn(s.editor, "pendingImages").mockReturnValueOnce(
      new Promise<void>((resolve) => (stored = resolve)),
    );
    const sent = s.controller.send("Make tasks");
    expect(s.view.state.readOnly).toBe(false);
    expect(s.backend.start).not.toHaveBeenCalled();
    stored();
    await sent;
    expect(s.backend.start).toHaveBeenCalledTimes(1);
    expect(s.view.state.readOnly).toBe(true);
  });
});
