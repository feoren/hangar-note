// The course of the chat in one open note (ADR 0050), without a window: start, poll, stop, keep,
// take back. It lives as long as the note is open; its history is in memory only. The editor holds
// the proposal; nothing here saves a note, and nothing keeps a proposal without the person.

import type {
  ChatBackend,
  ChatModel,
  ChatNote,
  Effort,
  Lost,
  ModelsView,
  NextView,
} from "./chatApi";
import type { NoteEditor } from "./editor";
import type { MessageKey } from "./i18n";
import { diffLines } from "./chatDiff";
import type { ChatLabels } from "./editorChat";
import { effortFor, type EffortChoices } from "./chatModels";
import {
  allowed,
  destinationOf,
  failureText,
  groupOf,
  nothingText,
  pickModel,
  startProblem,
  type Problem,
} from "./chatRules";

export type ChatEditor = Pick<
  NoteEditor,
  | "chatBegin"
  | "chatShow"
  | "chatKeep"
  | "chatEnd"
  | "chatWatch"
  | "chatUnselect"
  | "chatWritable"
  | "pendingImages"
  | "focus"
>;

/** Where a chat is. */
export interface ChatHost {
  editor: () => ChatEditor | null;
  /** Saves what was typed; `false` when the note is not saved. */
  flush: () => Promise<boolean>;
  /** The note as the notes area names it; `null` in a sticky note. */
  note: () => ChatNote | null;
}

export interface Entry {
  /** The mark of its run. */
  mark: number;
  /** Where its question went (`destinationOf`). */
  to: string;
  question: string;
  reply: string;
  status: MessageKey | null;
  /** The run failed after text had come: what it wrote is not a whole answer. */
  cut: boolean;
  outcome: "kept" | "discarded" | null;
}

export type Phase =
  | { kind: "idle" }
  | { kind: "starting" }
  | { kind: "writing"; thinking: boolean }
  | { kind: "proposal"; lost: Lost; places: number }
  | {
      kind: "consent";
      key: string;
      source: string;
      network: boolean;
      /** The model the question is about and where it went then. */
      model: string;
      target: string;
      question: string;
      /** The earlier turns go along (`true`) or stay here; `null` without any. */
      history: boolean | null;
    };

export interface ChatState {
  models: ModelsView | null;
  modelId: string | null;
  /** The levels chosen while this note is open. */
  efforts: EffortChoices;
  phase: Phase;
  entries: readonly Entry[];
  problem: Problem | null;
  /** The note is long and the model in use may cut it unnoticed. */
  unchecked: boolean;
  /** A proposal waits to be kept or discarded. */
  undecided: boolean;
  /** The agreement to the question shown is being told to the backend. */
  agreeing: boolean;
}

interface Proposal {
  text: string;
  lost: Lost;
  places: number;
  /** The mark of the run that made it. */
  mark: number;
}

let lastMark = 0;
/** Higher than every earlier one, also after the page was loaded again. */
export function newMark(): number {
  lastMark = Math.max(Date.now(), lastMark + 1);
  return lastMark;
}

const POLL_PAUSE_MS = 90;
const MODELS_PAUSE_MS = 2_000;
/** While the person looks at the list, a provider that was started appears by itself. */
const LOOK_PAUSE_MS = 5_000;
/** Longer than the backend's own limits: a question for the list that never ends blocks no other. */
const MODELS_LIMIT_MS = 45_000;
const MAX_FAILED_POLLS = 3;
const MAX_TURNS = 8;
/** A note this long may not fit a small local model, some of which cut without a word. */
export const LONG_NOTE_CHARS = 8_000;

export function createChatController(
  first: ChatHost,
  backend: ChatBackend,
  options: { shared: boolean; pause?: number },
) {
  let host = first;
  let state: ChatState = {
    models: null,
    modelId: null,
    efforts: {},
    phase: { kind: "idle" },
    entries: [],
    problem: null,
    unchecked: false,
    undecided: false,
    agreeing: false,
  };
  const listeners = new Set<() => void>();
  /** The mark of the latest run; an answer for an older one is ignored. */
  let run = 0;
  let labels: ChatLabels | undefined;
  /** The finished proposal the editor shows, `null` without one. */
  let proposal: Proposal | null = null;
  /** The editor holds a proposal of this controller. */
  let open: ChatEditor | null = null;
  let base = "";
  let selection: [number, number] | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  /** Text of the running answer has arrived. */
  let streamed = false;
  let watching = false;
  /** A question for the list of models is on its way; there is never a second one beside it. */
  let loading = false;
  /** The list is wanted anew since that question went out: asked once more after its answer. */
  let wanted = false;
  /** Nobody can see the panel: the list is not read until it is back in sight. */
  let resting = false;
  /** The open list outlived one answer without a list; the next one takes it away. */
  let stumbled = false;
  /** The window for choosing a model is open. */
  let choosing = false;
  /** The model in use went: the one chosen last no longer stands in for it. */
  let wentAway = false;
  /** Where the model in use went when a list last had it (`destinationOf`). */
  let usedTo: string | null = null;
  /** The model in use now goes elsewhere: none is in use until the person chooses again. */
  let unchosen = false;
  /** The model in use that a list left out, and where it went: taken up again once it is back. */
  let missed: { id: string; to: string | null } | null = null;

  const set = (next: Partial<ChatState>) => {
    state = { ...state, ...next, undecided: proposal !== null };
    for (const listener of listeners) listener();
  };
  const pause = () => new Promise((resolve) => setTimeout(resolve, options.pause ?? POLL_PAUSE_MS));

  const entry = (mark: number, change: Partial<Entry>) => {
    set({
      entries: state.entries.map((each) => (each.mark === mark ? { ...each, ...change } : each)),
    });
  };
  const showProposal = ({ lost, places }: Proposal) => {
    set({ phase: { kind: "proposal", lost, places } });
  };

  const closeEditor = () => {
    open?.chatEnd();
    open = null;
    proposal = null;
  };

  /** Back to what was there before the run: the earlier proposal, or nothing. */
  const settle = () => {
    if (proposal !== null && open !== null) {
      open.chatShow(proposal.text, true);
      showProposal(proposal);
      return;
    }
    closeEditor();
    set({ phase: { kind: "idle" } });
  };

  const cancelRun = () => {
    void backend.cancel(run).catch(() => null);
    run = newMark();
  };

  /** The note changed or its editor went: the proposal no longer fits. */
  const dropped = () => {
    const running = state.phase.kind === "writing" || state.phase.kind === "starting";
    const lost = { status: "chat.dropped", outcome: "discarded" } as const;
    if (proposal !== null) entry(proposal.mark, lost);
    open = null;
    proposal = null;
    if (running) {
      entry(run, lost);
      cancelRun();
    } else run = newMark();
    set({ phase: { kind: "idle" }, problem: { key: "chat.dropped" } });
  };

  const finish = (view: Extract<NextView, { state: "done" }>) => {
    const status: MessageKey | null =
      view.end === "failed"
        ? failureText(view.code)
        : view.end === "length"
          ? "chat.length"
          : view.end === "cancelled"
            ? "chat.stopped"
            : view.incomplete
              ? "chat.incomplete"
              : view.unchanged
                ? "chat.unchanged"
                : view.nothing !== null
                  ? nothingText(view.nothing)
                  : null;
    const cut = view.end === "failed" && (streamed || view.reply !== "");
    entry(run, { reply: view.reply, status, cut });
    if (view.end === "finished" && view.text !== null && open !== null) {
      const places = diffLines(base, view.text, true).length;
      proposal = { text: view.text, lost: view.lost, places, mark: run };
    }
    // The answer is the note as it is: there is nothing left to keep.
    if (view.unchanged && proposal !== null) {
      entry(proposal.mark, { outcome: "discarded" });
      proposal = null;
    }
    settle();
  };

  const poll = async (mine: number) => {
    let failed = 0;
    for (;;) {
      let view: NextView;
      try {
        view = await backend.next(mine);
      } catch {
        failed += 1;
        if (failed <= MAX_FAILED_POLLS && mine === run) {
          await pause();
          continue;
        }
        view = { state: "lost" };
      }
      if (mine !== run) return;
      failed = 0;
      if (view.state === "writing") {
        if (view.text !== null || view.reply !== "") streamed = true;
        if (view.text !== null) open?.chatShow(view.text, false);
        entry(mine, { reply: view.text === null ? view.reply : "" });
        set({ phase: { kind: "writing", thinking: view.thinking } });
      } else if (view.state === "done") {
        finish(view);
        return;
      } else {
        entry(mine, { status: "chat.lostRun" });
        settle();
        return;
      }
      await pause();
      if (mine !== run) return;
    }
  };

  const forgetModelsTimer = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };

  /** The person sees which providers are ready: in the open list, or because there is no model. */
  const looking = () =>
    choosing ||
    (state.models?.status === "ok" &&
      !state.models.models.some((model) => allowed(model, options.shared)));

  const askModels = () =>
    new Promise<ModelsView>((resolve) => {
      const limit = setTimeout(() => {
        resolve({ status: "unavailable", reason: "busy" });
      }, MODELS_LIMIT_MS);
      const end = (view: ModelsView) => {
        clearTimeout(limit);
        resolve(view);
      };
      backend.models().then(end, () => {
        end({ status: "unavailable", reason: "refused" });
      });
    });

  const loadModelsIn = (wait: number) => {
    if (!resting) timer = setTimeout(() => void loadModels(), wait);
  };

  const listed = (id: string | null) =>
    state.models?.status === "ok"
      ? state.models.models.find((model) => model.id === id)
      : undefined;

  /**
   * The same model id can lead to another computer or into the internet after its server moved.
   * The person chose the place too, so the choice ends with it; back to this computer is fine.
   */
  const movedAway = (models: readonly ChatModel[]) => {
    const now = models.find((model) => model.id === state.modelId);
    return (
      now !== undefined &&
      usedTo !== null &&
      destinationOf(now) !== usedTo &&
      groupOf(now) !== "here"
    );
  };

  const loadModels = async () => {
    forgetModelsTimer();
    if (resting) return;
    if (loading) {
      wanted = true;
      return;
    }
    loading = true;
    const view = await askModels();
    const outdated = wanted;
    loading = false;
    wanted = false;
    if (!watching) return;
    if (outdated) {
      void loadModels();
      return;
    }
    // Hangar has no time for the list right now, or did not answer once: the one being looked at
    // stays. Nothing is sent by it unchecked: the backend asks Hangar again before every question.
    if (choosing && view.status !== "ok" && state.models?.status === "ok") {
      if (view.reason === "busy") {
        loadModelsIn(LOOK_PAUSE_MS);
        return;
      }
      if (view.reason !== "notInstalled" && !stumbled) {
        stumbled = true;
        loadModelsIn(MODELS_PAUSE_MS);
        return;
      }
    }
    stumbled = false;
    // A run under way was sent where the person knew it to go: "nothing was sent" would be wrong.
    const changed: Problem =
      state.phase.kind === "starting" || state.phase.kind === "writing"
        ? { key: "chat.chooseFirst" }
        : { key: "chat.modelChanged" };
    if (view.status === "ok" && movedAway(view.models)) {
      unchosen = true;
      if (state.phase.kind === "consent") afterConsent();
      set({ modelId: null, problem: changed });
    }
    let { modelId, problem } = state;
    if (view.status === "ok") {
      const used = modelId;
      wentAway ||=
        used !== null &&
        !view.models.some((model) => model.id === used && allowed(model, options.shared));
      const has = (id: string) =>
        view.models.find((model) => model.id === id && allowed(model, options.shared));
      if (used !== null && has(used) === undefined) missed = { id: used, to: usedTo };
      const back = missed === null ? undefined : has(missed.id);
      if (missed !== null && back !== undefined) {
        // Elsewhere than before: the person chooses again, as when it moves while it is listed.
        unchosen = destinationOf(back) !== missed.to && groupOf(back) !== "here";
        modelId = unchosen ? null : back.id;
        if (unchosen) problem = changed;
        missed = null;
      } else if (missed !== null && !view.complete) {
        // Hangar is still looking; another model would step in for good.
        modelId = null;
      } else if (!unchosen) {
        modelId = pickModel(view.models, used, wentAway ? null : view.chosen, options.shared);
        if (modelId !== null) missed = null;
      }
      const now = view.models.find((model) => model.id === modelId);
      usedTo = now === undefined ? null : destinationOf(now);
      // Hangar answers again: what said it does not is out of date.
      if (problem?.key === "chat.needsHangar") problem = null;
      // A model is set again, so there is nothing left to choose.
      if (modelId !== null && problem?.key === "chat.chooseFirst") problem = null;
    }
    // The same answer changes nothing, so an open list is not drawn anew every few seconds.
    const same = JSON.stringify(view) === JSON.stringify(state.models);
    if (!same || modelId !== state.modelId || problem !== state.problem) {
      set({ models: same ? state.models : view, modelId, problem });
    }
    // Hangar starting, or a cloud way still being checked: asked again while the panel is open.
    const again =
      view.status === "ok"
        ? !view.complete
        : view.reason === "unreachable" || view.reason === "busy";
    const wait = again ? MODELS_PAUSE_MS : looking() ? LOOK_PAUSE_MS : null;
    if (wait !== null) loadModelsIn(wait);
  };

  const history = (to: string) =>
    state.entries
      .filter(
        (each) => each.to === to && (each.status === null || each.status === "chat.unchanged"),
      )
      .slice(-MAX_TURNS)
      .map((each) => ({
        question: each.question,
        answer:
          each.reply ||
          (each.outcome === "discarded"
            ? "(proposed a change, the person discarded it)"
            : "(changed the note)"),
      }));

  /** `true` once the question went out, so the input can be emptied. */
  const send = async (question: string): Promise<boolean> => {
    const words = question.trim();
    const before = state.phase.kind;
    const model = state.modelId;
    if (words === "" || before === "starting" || before === "writing" || state.agreeing) {
      return false;
    }
    // What the window shows now is what goes with the question.
    const shown = listed(model);
    if (model === null || shown === undefined) {
      set({ problem: { key: "chat.chooseFirst" } });
      return false;
    }
    const effort = effortFor(
      shown,
      state.efforts,
      state.models?.status === "ok" ? state.models.efforts : {},
    );
    // Asked before every question, a follow-up to an open proposal too: nothing goes out that
    // could not be kept.
    if (open !== null && !open.chatWritable()) {
      set({ problem: { key: "chat.readOnly" } });
      return false;
    }
    run = newMark();
    const mine = run;
    const to = destinationOf(shown);
    set({ phase: { kind: "starting" }, problem: null });
    if (open === null) {
      const editor = host.editor();
      // Pasted images still on their way have to be in the note before the note locks; another
      // one may be pasted while the first is waited for.
      for (let images = editor?.pendingImages(); images; images = editor?.pendingImages()) {
        await images;
        if (mine !== run) return false;
      }
      const snapshot = editor?.chatBegin(dropped, labels) ?? null;
      if (editor === null || snapshot === null) {
        set({ phase: { kind: "idle" }, problem: { key: "chat.readOnly" } });
        return false;
      }
      open = editor;
      base = snapshot.text;
      selection = snapshot.selection;
    }
    const fail = (problem: Problem) => {
      settle();
      set({ problem });
      return false;
    };
    const saved = await host.flush().catch(() => false);
    if (mine !== run) return false;
    if (!saved) return fail({ key: "chat.notSaved" });
    set({
      unchecked: (proposal?.text ?? base).length > LONG_NOTE_CHARS && shown.lengthChecked === false,
    });
    let view;
    try {
      view = await backend.start(mine, host.note(), {
        text: base,
        selection: proposal === null ? selection : null,
        model,
        target: shown.target,
        effort,
        question: words,
        history: history(to),
        draft: proposal?.text ?? null,
      });
    } catch {
      view = { status: "unavailable", reason: "refused" } as const;
    }
    if (mine !== run) {
      // Stopped while it started: the run must not go on.
      if (view.status === "started") void backend.cancel(mine).catch(() => null);
      return false;
    }
    if (view.status === "started") {
      streamed = false;
      set({
        entries: [
          ...state.entries,
          {
            mark: mine,
            to,
            question: words,
            reply: "",
            status: null,
            cut: false,
            outcome: null,
          },
        ],
        phase: { kind: "writing", thinking: false },
      });
      void poll(mine);
      return true;
    }
    if (view.status === "consent") {
      settle();
      const { key, source, network } = view;
      // With a proposal open the question stands beside it.
      const along = state.entries.length === 0 ? null : history(to).length > 0;
      set({
        phase: {
          kind: "consent",
          key,
          source,
          network,
          model,
          target: shown.target,
          question: words,
          history: along,
        },
      });
      return false;
    }
    if (view.status === "cancelled") {
      settle();
      return false;
    }
    if (["modelGone", "modelChanged", "unavailable"].includes(view.status)) void loadModels();
    const problem = startProblem(view);
    return fail(problem ?? { key: "chat.unavailable" });
  };

  const asking = () => state.phase.kind === "consent";

  const afterConsent = () => {
    if (proposal !== null) showProposal(proposal);
    else set({ phase: { kind: "idle" } });
  };

  /** Closes the question when its model or where it goes is no longer what it named. */
  const moved = (phase: Extract<Phase, { kind: "consent" }>) => {
    const now = listed(state.modelId);
    if (state.modelId === phase.model && now?.target === phase.target) return false;
    afterConsent();
    set({ problem: { key: "chat.modelChanged" } });
    return true;
  };

  return {
    attach: (next: ChatHost) => {
      host = next;
    },
    /** How long the note is and whether a part is selected, while the panel is open. */
    watchNote: (listener: (note: { length: number; selected: boolean }) => void) =>
      host.editor()?.chatWatch(listener) ?? (() => undefined),
    unselect: () => {
      host.editor()?.chatUnselect();
    },
    /** The words a screen reader says before the lines of a proposal. */
    describe: (next: ChatLabels) => {
      labels = next;
    },
    get: () => state,
    subscribe: (listener: () => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    /** The panel opened: read the models, again while Hangar is not there yet. */
    watch: () => {
      watching = true;
      void loadModels();
    },
    /** The panel closed: a run stops and a proposal goes; the history stays. */
    close: () => {
      watching = false;
      choosing = false;
      stumbled = false;
      forgetModelsTimer();
      const { kind } = state.phase;
      if (kind === "writing" || kind === "starting") {
        entry(run, { status: "chat.stopped" });
        cancelRun();
      }
      if (proposal !== null) entry(proposal.mark, { outcome: "discarded" });
      closeEditor();
      set({ phase: { kind: "idle" }, problem: null });
    },
    send,
    choose: (id: string) => {
      // The open question was about the other model; its text stays in the input.
      if (state.phase.kind === "consent") afterConsent();
      const model = listed(id);
      usedTo = model === undefined ? null : destinationOf(model);
      unchosen = false;
      missed = null;
      set({ modelId: id, problem: null });
    },
    /** `null`: back to the provider's own default. */
    chooseEffort: (id: string, effort: Effort | null) => {
      set({ efforts: { ...state.efforts, [id]: effort } });
    },
    /** The list of models opened or closed: while it is open it is read again and again. */
    look: (open: boolean) => {
      choosing = open;
      if (open) {
        if (watching && !loading) void loadModels();
      } else if (
        !stumbled &&
        state.models?.status === "ok" &&
        state.models.complete &&
        !looking()
      ) {
        forgetModelsTimer();
      }
    },
    /** Out of sight (window hidden, note rolled up) or back: a run goes on, the list waits. */
    rest: (hidden: boolean) => {
      if (hidden === resting) return;
      resting = hidden;
      if (resting) forgetModelsTimer();
      else if (watching) void loadModels();
    },
    stop: () => {
      const { kind } = state.phase;
      if (kind !== "writing" && kind !== "starting") return;
      entry(run, { status: "chat.stopped" });
      cancelRun();
      settle();
    },
    keep: () => {
      if (state.phase.kind !== "proposal" || open === null || proposal === null) return;
      if (!open.chatKeep()) {
        set({ problem: { key: "chat.keepFailed" } });
        return;
      }
      const { mark } = proposal;
      open = null;
      proposal = null;
      entry(mark, { outcome: "kept" });
      set({ phase: { kind: "idle" }, problem: null });
    },
    discard: () => {
      if (state.phase.kind !== "proposal" || proposal === null) return;
      entry(proposal.mark, { outcome: "discarded" });
      closeEditor();
      set({ phase: { kind: "idle" }, problem: null });
    },
    agree: async () => {
      const { phase } = state;
      if (phase.kind !== "consent" || state.agreeing || moved(phase)) return false;
      set({ agreeing: true });
      try {
        await backend.consent(phase.key);
        // Declined, closed or overtaken meanwhile: taken back before anything else can be sent.
        if (state.phase !== phase) {
          await backend.cancel(run).catch(() => null);
          return false;
        }
      } catch {
        set({ problem: { key: "chat.unavailable" } });
        return false;
      } finally {
        set({ agreeing: false });
      }
      if (moved(phase)) {
        void backend.cancel(run).catch(() => null);
        return false;
      }
      afterConsent();
      const sending = send(phase.question);
      const mine = run;
      const sent = await sending;
      // Nothing went out, the note could not be saved for example: the consent was for this question
      // and must not wait for the next one. A newer run is left alone.
      if (!sent && mine === run && !asking()) {
        await backend.cancel(mine).catch(() => null);
      }
      return sent;
    },
    decline: () => {
      if (state.phase.kind === "consent") afterConsent();
    },
    startHangar: async () => {
      try {
        await backend.startHangar();
        void loadModels();
      } catch {
        set({ problem: { key: "chat.startFailed" } });
      }
    },
  };
}

export type ChatController = ReturnType<typeof createChatController>;
