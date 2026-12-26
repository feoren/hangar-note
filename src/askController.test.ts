import { describe, expect, it, vi } from "vitest";

import type { AskBackend, Preview, PrepareView, Source } from "./askApi";
import { createAskController } from "./askController";
import type { ChatBackend, ModelsView, NextView, StartView } from "./chatApi";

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

const source = (n: number, id: string): Source => ({
  n,
  folderKey: "general",
  path: null,
  id,
  title: `Note ${id}`,
  project: null,
  archived: false,
  passages: [{ line: 2, text: "marker" }],
  cut: false,
  matched: [],
});

const preview = (token: number, cloud: boolean, excluded: number[] = []): Preview => ({
  token,
  sources: [source(1, "a"), source(2, "b")],
  excluded,
  messages: [{ role: "user", content: "marker" }],
  turns: 0,
  more: 0,
  partial: false,
  provider: cloud ? "Cloud" : "Ollama",
  cloud,
  network: false,
});

const model = (id: string, place: "local" | "cloud") => ({
  id,
  name: id,
  source: place === "cloud" ? "Cloud" : "Ollama",
  provider: "p",
  place,
  network: false,
  target: "t",
  recommended: true,
  efforts: [],
});

async function harness(options: { cloud?: boolean } = {}) {
  const cloud = options.cloud ?? false;
  const list: ModelsView = {
    status: "ok",
    models: [
      {
        id: "m",
        name: "m",
        source: cloud ? "Cloud" : "Ollama",
        provider: "p",
        place: cloud ? "cloud" : "local",
        network: false,
        target: "t",
        recommended: true,
        efforts: [],
      },
      model("other-local", "local"),
      model("other-cloud", "cloud"),
      model("third-cloud", "cloud"),
    ],
    complete: true,
    chosen: "m",
    consents: [],
    providers: [],
    efforts: {},
  };
  const models: ChatBackend = {
    models: vi.fn(() => Promise.resolve(list)),
    start: vi.fn(),
    next: vi.fn(),
    cancel: vi.fn(() => Promise.resolve()),
    consent: vi.fn(() => Promise.resolve()),
    startHangar: vi.fn(() => Promise.resolve()),
  };
  const views: PrepareView[] = [];
  const backend = {
    prepare: vi.fn<AskBackend["prepare"]>(() =>
      Promise.resolve(views.shift() ?? { status: "ready", ...preview(1, cloud) }),
    ),
    exclude: vi.fn<AskBackend["exclude"]>((token, excluded) =>
      Promise.resolve(preview(token + 1, cloud, excluded)),
    ),
    start: vi.fn<AskBackend["start"]>(() => Promise.resolve<StartView>({ status: "started" })),
    reset: vi.fn(() => Promise.resolve()),
    next: vi.fn<AskBackend["next"]>(() =>
      Promise.resolve<NextView>({
        state: "done",
        end: "finished",
        code: null,
        reply: "Friday [1]",
        text: null,
        lost: NOTHING_LOST,
        incomplete: false,
        unchanged: false,
        nothing: null,
      }),
    ),
    cancel: vi.fn(() => Promise.resolve()),
    consent: vi.fn(() => Promise.resolve()),
  };
  const controller = createAskController(backend, models, { pause: 0 });
  controller.chat.watch();
  await vi.waitFor(() => {
    expect(controller.chat.get().modelId).toBe("m");
  });
  return { controller, backend, views };
}

const settled = () => new Promise((resolve) => setTimeout(resolve, 10));

describe("asking all notes", () => {
  it("sends at once to a model on this computer and keeps what was sent", async () => {
    const { controller, backend } = await harness();
    expect(await controller.ask("When?")).toBe(true);
    await settled();
    expect(backend.start).toHaveBeenCalledWith(expect.any(Number), 1, null);
    const [turn] = controller.get().turns;
    expect(turn?.reply).toBe("Friday [1]");
    expect(turn?.sources.map((each) => each.id)).toEqual(["a", "b"]);
    expect(turn?.place).toBe("here");
    controller.chat.close();
  });

  it("shows first and sends only on the button where the model is elsewhere", async () => {
    const { controller, backend } = await harness({ cloud: true });
    await controller.ask("When?");
    await settled();
    expect(controller.get().phase.kind).toBe("review");
    expect(backend.start).not.toHaveBeenCalled();
    await controller.include(source(2, "b"), false);
    expect(backend.exclude).toHaveBeenCalledWith(1, [2]);
    await controller.send();
    await settled();
    expect(backend.start).toHaveBeenCalledWith(expect.any(Number), 2, null);
    expect(controller.get().turns[0]?.sources.map((each) => each.id)).toEqual(["a"]);
    controller.chat.close();
  });

  it("asks for consent and sends the same preview after it", async () => {
    const { controller, backend } = await harness({ cloud: true });
    backend.start.mockResolvedValueOnce({
      status: "consent",
      key: "cloud:Cloud",
      source: "Cloud",
      network: false,
    });
    await controller.ask("When?");
    await controller.send();
    expect(controller.get().phase.kind).toBe("consent");
    await controller.agree();
    await settled();
    expect(backend.consent).toHaveBeenCalledWith("cloud:Cloud");
    expect(backend.start.mock.calls.map((call) => call[1])).toEqual([1, 1]);
    controller.chat.close();
  });

  it("shows anew, without sending, when a note changed meanwhile", async () => {
    const { controller, backend } = await harness();
    backend.start.mockResolvedValueOnce({ status: "changed" });
    await controller.ask("When?");
    await settled();
    // Prepared again, and although the model is on this computer it now waits for the button.
    expect(backend.prepare).toHaveBeenCalledTimes(2);
    expect(backend.start).toHaveBeenCalledTimes(1);
    expect(controller.get().phase.kind).toBe("review");
    expect(controller.get().problem?.key).toBe("ask.changed");
    controller.chat.close();
  });

  it("says that nothing was found and sends nothing", async () => {
    const { controller, backend, views } = await harness();
    views.push({ status: "nothing", partial: false });
    expect(await controller.ask("When?")).toBe(false);
    expect(controller.get().nothing).toEqual({ partial: false });
    expect(backend.start).not.toHaveBeenCalled();
    controller.chat.close();
  });

  it("forgets everything on starting over", async () => {
    const { controller, backend } = await harness();
    await controller.ask("When?");
    await settled();
    controller.reset();
    expect(controller.get().turns).toEqual([]);
    expect(backend.reset).toHaveBeenCalled();
    controller.chat.close();
  });

  it("keeps a left out note out when the same question is entered again", async () => {
    const { controller, backend } = await harness({ cloud: true });
    await controller.ask("When?");
    await controller.include(source(2, "b"), false);
    // Enter with the same question in the field is not a second send.
    expect(await controller.ask("When?")).toBe(false);
    expect(backend.prepare).toHaveBeenCalledTimes(1);
    backend.start.mockResolvedValueOnce({ status: "changed" });
    await controller.send();
    await settled();
    expect(backend.exclude).toHaveBeenLastCalledWith(1, [2]);
    controller.setArchive(true);
    await settled();
    expect(backend.exclude).toHaveBeenLastCalledWith(1, [2]);
    controller.chat.close();
  });

  it("keeps what is typed, and clears the field only of the question sent", async () => {
    const { controller } = await harness({ cloud: true });
    controller.setDraft("When?");
    await controller.ask("When?");
    controller.setDraft("When? And where?");
    await controller.send();
    await settled();
    expect(controller.get().draft).toBe("When? And where?");
    controller.setDraft("Who?");
    await controller.ask("Who?");
    await controller.send();
    await settled();
    expect(controller.get().draft).toBe("");
    controller.chat.close();
  });

  it("stays on the shown passages while they are chosen anew", async () => {
    const { controller, backend } = await harness({ cloud: true });
    await controller.ask("When?");
    backend.start.mockResolvedValueOnce({ status: "changed" });
    let release: (view: PrepareView) => void = () => undefined;
    backend.prepare.mockReturnValueOnce(new Promise((resolve) => (release = resolve)));
    const sending = controller.send();
    await settled();
    expect(controller.get().phase).toMatchObject({ kind: "preparing", preview: { token: 1 } });
    release({ status: "ready", ...preview(5, true) });
    await sending;
    expect(controller.get().phase).toMatchObject({ kind: "review", preview: { token: 5 } });
    controller.chat.close();
  });

  it("stops an answer in its middle", async () => {
    const { controller, backend } = await harness();
    backend.next.mockResolvedValue({
      state: "writing",
      reply: "Fri",
      text: null,
      thinking: false,
    });
    await controller.ask("When?");
    await settled();
    controller.stop();
    expect(backend.cancel).toHaveBeenCalled();
    expect(controller.get().turns[0]).toMatchObject({ reply: "Fri", status: "ask.stopped" });
    expect(controller.get().phase.kind).toBe("idle");
    controller.chat.close();
  });

  it("says that Hangar is busy and keeps the passages", async () => {
    const { controller, backend } = await harness({ cloud: true });
    backend.start.mockResolvedValueOnce({ status: "busy", retryMs: null });
    await controller.ask("When?");
    await controller.send();
    expect(controller.get().phase.kind).toBe("review");
    expect(controller.get().problem).not.toBeNull();
    controller.chat.close();
  });

  it("marks a run that got lost", async () => {
    const { controller, backend } = await harness();
    backend.next.mockResolvedValue({ state: "lost" });
    await controller.ask("When?");
    await settled();
    expect(controller.get().turns[0]?.status).toBe("ask.lostRun");
    controller.chat.close();
  });

  it("empties the page for a note that was locked, and drops one that was deleted", async () => {
    const { controller, backend } = await harness();
    await controller.ask("When?");
    await settled();
    await controller.check((each) => Promise.resolve(each.id === "b" ? "deleted" : "here"));
    expect(controller.get().turns[0]?.sources.map((each) => each.id)).toEqual(["a"]);
    expect(controller.get().emptied).toBe(false);
    await controller.check(() => Promise.resolve("locked"));
    expect(controller.get().turns).toEqual([]);
    expect(controller.get().emptied).toBe(true);
    expect(backend.reset).toHaveBeenCalled();
    controller.chat.close();
  });

  it.each([
    ["on this computer", false, "other-cloud"],
    ["in the internet", true, "third-cloud"],
  ])("chooses anew when a model %s is changed during the search", async (_, cloud, next) => {
    const { controller, backend } = await harness({ cloud });
    let release: (view: PrepareView) => void = () => undefined;
    backend.prepare.mockReturnValueOnce(new Promise((resolve) => (release = resolve)));
    backend.prepare.mockResolvedValue({ status: "ready", ...preview(7, true) });
    const asking = controller.ask("When?");
    controller.chat.choose(next);
    release({ status: "ready", ...preview(1, cloud) });
    await asking;
    await settled();
    expect(backend.prepare).toHaveBeenCalledTimes(2);
    expect(backend.prepare.mock.calls[1]?.[1].model).toBe(next);
    expect(controller.get().phase).toMatchObject({ kind: "review", preview: { token: 7 } });
    expect(controller.get().model).toBe(next);
    expect(backend.start).not.toHaveBeenCalled();
    controller.chat.close();
  });

  it("does not send by itself when the model changes under an open card", async () => {
    const { controller, backend } = await harness({ cloud: true });
    await controller.ask("When?");
    backend.prepare.mockResolvedValue({ status: "ready", ...preview(3, false) });
    controller.chat.choose("other-local");
    await settled();
    expect(controller.get().phase.kind).toBe("review");
    expect(controller.get().problem?.key).toBe("ask.otherModel");
    expect(controller.get().model).toBe("other-local");
    expect(backend.start).not.toHaveBeenCalled();
    controller.chat.close();
  });

  it("chooses anew when the archive is ticked under an open card", async () => {
    const { controller, backend } = await harness({ cloud: true });
    await controller.ask("When?");
    controller.setArchive(true);
    await settled();
    expect(backend.prepare.mock.calls[1]?.[1].includeArchive).toBe(true);
    expect(controller.get().phase.kind).toBe("review");
    expect(backend.start).not.toHaveBeenCalled();
    controller.chat.close();
  });

  it("forgets the typed question with a locked note", async () => {
    const { controller } = await harness();
    await controller.ask("When?");
    await settled();
    controller.setDraft("And where?");
    await controller.check(() => Promise.resolve("locked"));
    expect(controller.get().draft).toBe("");
    controller.chat.close();
  });
});
