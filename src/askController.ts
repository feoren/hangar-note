// The course of "Ask your notes" (ADR 0070) without a window: prepare, show, send, poll, stop. The
// models, their levels and "Start Hangar" are the chat's own (chatController.ts), used here without
// an editor. The turns live in memory only, as long as the notes area does.

import type { AskBackend, Preview, PrepareView, Source } from "./askApi";
import type { ChatBackend, ChatModel, NextView } from "./chatApi";
import { createChatController, newMark } from "./chatController";
import { effortFor } from "./chatModels";
import { failureText, startProblem, unavailableText, type Problem } from "./chatRules";
import { placeOf } from "./askRules";
import type { MessageKey } from "./i18n";

export interface AskTurn {
  mark: number;
  question: string;
  reply: string;
  status: MessageKey | null;
  /** What was sent for it. */
  sources: Source[];
  provider: string;
  place: "here" | "network" | "cloud";
}

export type AskPhase =
  | { kind: "idle" }
  /** `preview`: chosen anew; the passages shown before stay in sight meanwhile. */
  | { kind: "preparing"; preview?: Preview }
  | { kind: "review"; preview: Preview }
  | { kind: "consent"; preview: Preview; key: string; source: string; network: boolean }
  /** `quiet`: sent at once to a model on this computer, without the card. */
  | { kind: "starting"; preview: Preview; quiet: boolean }
  | { kind: "writing"; thinking: boolean };

export interface AskState {
  phase: AskPhase;
  /** The question the shown passages belong to. */
  question: string;
  turns: readonly AskTurn[];
  problem: Problem | null;
  /** The last question found no note: nothing was sent. */
  nothing: { partial: boolean } | null;
  includeArchive: boolean;
  /** A note is being left out or taken back: what is shown is not yet what would be sent. */
  choosing: boolean;
  /** What is typed in the question field; it outlives the page. */
  draft: string;
  /** The name of the model the shown passages were chosen for. */
  model: string;
  /** The page was emptied because a note of it was locked. */
  emptied: boolean;
}

/** How a note of an earlier question stands now. */
export type NoteLook = (source: Source) => Promise<"here" | "deleted" | "locked">;

const POLL_PAUSE_MS = 90;
const MAX_FAILED_POLLS = 3;

const key = (source: Source) => `${source.folderKey}\n${source.id}`;

export function createAskController(
  backend: AskBackend,
  models: ChatBackend,
  options: { pause?: number } = {},
) {
  const chat = createChatController(
    { editor: () => null, flush: () => Promise.resolve(true), note: () => null },
    models,
    { shared: false },
  );
  let state: AskState = {
    phase: { kind: "idle" },
    question: "",
    turns: [],
    problem: null,
    nothing: null,
    includeArchive: false,
    choosing: false,
    draft: "",
    model: "",
    emptied: false,
  };
  const listeners = new Set<() => void>();
  /** The mark of the latest step; an answer for an older one is ignored. */
  let step = 0;
  /** The model and destination the shown passages were prepared for. */
  let preparedFor: { id: string; target: string } | null = null;
  /** The notes the person left out of the question shown. */
  let left = new Set<string>();

  const set = (next: Partial<AskState>) => {
    state = { ...state, ...next };
    for (const listener of listeners) listener();
  };
  const turn = (mark: number, change: Partial<AskTurn>) => {
    set({ turns: state.turns.map((each) => (each.mark === mark ? { ...each, ...change } : each)) });
  };
  const pause = () => new Promise((resolve) => setTimeout(resolve, options.pause ?? POLL_PAUSE_MS));

  const current = (): ChatModel | undefined => {
    const { models: list, modelId } = chat.get();
    return list?.status === "ok" ? list.models.find((model) => model.id === modelId) : undefined;
  };

  const cancel = () => {
    void backend.cancel(step).catch(() => null);
    step = newMark();
  };

  const fail = (problem: Problem | null) => {
    set({ phase: { kind: "idle" }, problem, choosing: false });
  };

  const poll = async (mine: number) => {
    let failed = 0;
    for (;;) {
      let view: NextView;
      try {
        view = await backend.next(mine);
      } catch {
        failed += 1;
        if (failed <= MAX_FAILED_POLLS && mine === step) {
          await pause();
          continue;
        }
        view = { state: "lost" };
      }
      if (mine !== step) return;
      failed = 0;
      if (view.state === "writing") {
        turn(mine, { reply: view.reply });
        set({ phase: { kind: "writing", thinking: view.thinking } });
      } else if (view.state === "done") {
        const status: MessageKey | null =
          view.end === "failed"
            ? view.code === "too-long"
              ? "ask.tooMuch"
              : failureText(view.code)
            : view.end === "length"
              ? "ask.length"
              : view.end === "cancelled"
                ? "ask.stopped"
                : view.reply === ""
                  ? "ask.emptyAnswer"
                  : null;
        turn(mine, { reply: view.reply, status });
        set({ phase: { kind: "idle" } });
        return;
      } else {
        turn(mine, { status: "ask.lostRun" });
        set({ phase: { kind: "idle" } });
        return;
      }
      await pause();
      if (mine !== step) return;
    }
  };

  /** The model in use goes elsewhere than the one the passages were chosen for, or is another. */
  const changed = (model: ChatModel) =>
    model.id !== preparedFor?.id || model.target !== preparedFor.target;

  const send = async (preview: Preview, quiet: boolean) => {
    const model = current();
    if (model === undefined) {
      fail({ key: "chat.chooseFirst" });
      return;
    }
    // Only the model the passages were chosen and shown for gets them.
    if (changed(model)) {
      await prepare(state.question, { key: "ask.otherModel" }, preview);
      return;
    }
    const { efforts, models: list } = chat.get();
    const effort = effortFor(model, efforts, list?.status === "ok" ? list.efforts : {});
    step = newMark();
    const mine = step;
    set({ phase: { kind: "starting", preview, quiet }, problem: null });
    let view;
    try {
      view = await backend.start(mine, preview.token, effort);
    } catch {
      view = { status: "unavailable", reason: "refused" } as const;
    }
    if (mine !== step) {
      if (view.status === "started") void backend.cancel(mine).catch(() => null);
      return;
    }
    switch (view.status) {
      case "started": {
        const sources = preview.sources.filter((source) => !preview.excluded.includes(source.n));
        const entry: AskTurn = {
          mark: mine,
          question: state.question,
          reply: "",
          status: null,
          sources,
          provider: preview.provider,
          place: placeOf(preview),
        };
        set({
          turns: [...state.turns, entry],
          phase: { kind: "writing", thinking: false },
          // Only the question that went is taken from the field.
          draft: state.draft.trim() === state.question ? "" : state.draft,
        });
        void poll(mine);
        return;
      }
      case "consent": {
        const { key: asked, source, network } = view;
        set({ phase: { kind: "consent", preview, key: asked, source, network } });
        return;
      }
      case "cancelled":
        set({ phase: { kind: "review", preview } });
        return;
      case "changed":
        // A note is no longer as shown: shown anew, and only the button sends it.
        await prepare(state.question, { key: "ask.changed" }, preview);
        return;
      default: {
        const problem =
          view.status === "tooLong"
            ? { key: "ask.tooMuch" as const }
            : view.status === "unavailable" && view.reason !== "busy"
              ? { key: needs(view.reason) }
              : startProblem(view);
        if (view.status !== "busy") chat.watch();
        // The shown passages stay, so the button can be tried again.
        set({ phase: { kind: "review", preview }, problem });
      }
    }
  };

  const needs = (reason: "notInstalled" | "unreachable" | "outdated" | "refused"): MessageKey =>
    reason === "notInstalled" || reason === "unreachable"
      ? "ask.needsHangar"
      : unavailableText(reason);

  /**
   * Chooses the passages for `text` and shows them. A model on this computer gets them at once,
   * unless something changed since they were last shown (`notice`).
   */
  const prepare = async (text: string, notice: Problem | null = null, before?: Preview) => {
    const model = current();
    if (model === undefined) {
      fail({ key: "chat.chooseFirst" });
      return false;
    }
    step = newMark();
    const mine = step;
    preparedFor = { id: model.id, target: model.target };
    set({
      phase: { kind: "preparing", ...(before === undefined ? {} : { preview: before }) },
      question: text,
      problem: notice,
      nothing: null,
      choosing: false,
    });
    let view: PrepareView;
    try {
      view = await backend.prepare(mine, {
        question: text,
        model: model.id,
        target: model.target,
        includeArchive: state.includeArchive,
      });
    } catch {
      view = { status: "unavailable", reason: "refused" };
    }
    if (mine !== step) return false;
    if (view.status === "ready") {
      let preview: Preview = view;
      // The notes the person left out before stay out.
      const out = preview.sources.filter((source) => left.has(key(source))).map((each) => each.n);
      if (out.length > 0) {
        const less = await backend.exclude(preview.token, out).catch(() => null);
        if (mine !== step) return false;
        if (less === null) {
          fail({ key: "chat.unavailable" });
          return false;
        }
        preview = less;
      }
      set({ model: model.name });
      if (notice === null && placeOf(preview) === "here") void send(preview, true);
      else set({ phase: { kind: "review", preview } });
      return true;
    }
    if (view.status === "nothing") {
      set({ phase: { kind: "idle" }, nothing: { partial: view.partial } });
      return false;
    }
    if (view.status !== "cancelled") {
      const problem: Problem =
        view.status === "tooLong"
          ? { key: "ask.tooMuch" }
          : view.status === "unavailable"
            ? { key: view.reason === "busy" ? "chat.busy" : needs(view.reason) }
            : view.status === "busy"
              ? { key: "chat.busy" }
              : view.status === "modelGone"
                ? { key: "chat.modelGone" }
                : { key: "chat.modelChanged" };
      chat.watch();
      fail(problem);
    } else set({ phase: { kind: "idle" } });
    return false;
  };

  const shownPreview = () =>
    state.phase.kind === "review" || state.phase.kind === "consent" ? state.phase.preview : null;

  // Another model, or the same one elsewhere: what is shown or looked for is for another
  // destination. Chosen anew, and only the button sends it.
  chat.subscribe(() => {
    const { phase } = state;
    if (phase.kind !== "preparing" && shownPreview() === null) return;
    const model = current();
    if (model === undefined || preparedFor === null || !changed(model)) return;
    const before = "preview" in phase ? phase.preview : undefined;
    void prepare(state.question, { key: "ask.otherModel" }, before);
  });

  return {
    chat,
    get: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    /** `true` once the question was taken, so the input can be emptied. */
    ask: async (text: string) => {
      const words = text.trim();
      const busy = state.phase.kind !== "idle" && state.phase.kind !== "review";
      if (words === "" || busy) return false;
      const same = words === state.question;
      // The same question shown already: only the button sends it.
      if (same && state.phase.kind === "review") return false;
      if (!same || state.phase.kind === "idle") left = new Set();
      set({ emptied: false });
      return prepare(words);
    },
    /** The button "Send": exactly what is shown goes. */
    send: async () => {
      if (state.phase.kind !== "review" || state.choosing) return;
      await send(state.phase.preview, false);
    },
    setDraft: (draft: string) => {
      set({ draft });
    },
    /**
     * Looks whether the notes shown are still there. A locked one empties the page, since an
     * answer may quote it; a deleted one loses its passages and its title.
     */
    check: async (look: NoteLook) => {
      const card = "preview" in state.phase ? state.phase.preview : undefined;
      const shown = [...state.turns.flatMap((each) => each.sources), ...(card?.sources ?? [])];
      const unique = [...new Map(shown.map((source) => [key(source), source])).values()];
      const looks = await Promise.all(
        unique.map(async (source) => ({ source, stands: await look(source) })),
      );
      if (looks.some((each) => each.stands === "locked")) {
        cancel();
        left = new Set();
        void backend.reset().catch(() => null);
        set({
          phase: { kind: "idle" },
          question: "",
          turns: [],
          problem: null,
          nothing: null,
          choosing: false,
          draft: "",
          emptied: true,
        });
        return;
      }
      const gone = new Set(
        looks.filter((each) => each.stands === "deleted").map((each) => key(each.source)),
      );
      if (gone.size === 0) return;
      const stays = (source: Source) => !gone.has(key(source));
      set({
        turns: state.turns.map((each) => ({ ...each, sources: each.sources.filter(stays) })),
      });
      const preview = shownPreview();
      if (preview !== null && !preview.sources.every(stays)) {
        await prepare(state.question, { key: "ask.changed" });
      }
    },
    include: async (source: Source, include: boolean) => {
      if (state.phase.kind !== "review" || state.choosing) return;
      const { preview } = state.phase;
      if (include) left.delete(key(source));
      else left.add(key(source));
      const excluded = preview.sources.filter((each) => left.has(key(each))).map((each) => each.n);
      const mine = step;
      set({ choosing: true });
      const next = await backend.exclude(preview.token, excluded).catch(() => null);
      if (mine !== step) return;
      if (next === null) await prepare(state.question, { key: "ask.changed" }, preview);
      else set({ phase: { kind: "review", preview: next }, choosing: false });
    },
    agree: async () => {
      const { phase } = state;
      if (phase.kind !== "consent") return;
      try {
        await backend.consent(phase.key);
      } catch {
        set({ problem: { key: "chat.unavailable" } });
        return;
      }
      // Declined or overtaken meanwhile: taken back.
      if (state.phase !== phase) {
        void backend.cancel(step).catch(() => null);
        return;
      }
      await send(phase.preview, false);
    },
    decline: () => {
      if (state.phase.kind !== "consent") return;
      set({ phase: { kind: "review", preview: state.phase.preview } });
    },
    /** Back to the question: the shown passages are not sent. */
    dismiss: () => {
      if (state.phase.kind === "idle" || state.phase.kind === "writing") return;
      cancel();
      set({ phase: { kind: "idle" }, problem: null, choosing: false });
    },
    stop: () => {
      const { kind } = state.phase;
      if (kind === "idle") return;
      if (kind === "writing") turn(step, { status: "ask.stopped" });
      cancel();
      set({ phase: { kind: "idle" }, problem: null, choosing: false });
    },
    setArchive: (includeArchive: boolean) => {
      set({ includeArchive, nothing: null });
      const before = shownPreview();
      if (before !== null) void prepare(state.question, { key: "ask.otherNotes" }, before);
    },
    /** "Start over": nothing of the earlier questions stays. */
    reset: () => {
      cancel();
      left = new Set();
      void backend.reset().catch(() => null);
      set({
        phase: { kind: "idle" },
        turns: [],
        problem: null,
        nothing: null,
        choosing: false,
        emptied: false,
      });
    },
  };
}

export type AskController = ReturnType<typeof createAskController>;
