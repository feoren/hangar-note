// What the chat panel decides without a window (ADR 0050): which model to offer by default, how
// the models are grouped and which sentence belongs to each way a run can end.

import type { ChatModel, FailCode, Lost, StartView, Unavailable } from "./chatApi";
import type { MessageKey, Translate } from "./i18n";

/** The key went to the chat panel: the note's own keys leave it alone. */
export function inChat(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest(".note-chat") !== null;
}

export type ModelGroup = "here" | "network" | "cloud";

export function groupOf(model: ChatModel): ModelGroup {
  if (model.place === "cloud") return "cloud";
  return model.network ? "network" : "here";
}

/** A shared note is read on this computer only. */
export function allowed(model: ChatModel, shared: boolean): boolean {
  return !shared || groupOf(model) === "here";
}

const FIT_ORDER = { good: 0, slower: 1, unknown: 2, tooLarge: 3 } as const;

/** Where a question goes, to keep a conversation with one destination from reaching another. */
export function destinationOf(model: ChatModel): string {
  return groupOf(model) === "here" ? "here" : `${model.source}\u0000${model.target}`;
}

/**
 * The model to start with: the one in use, else the one chosen last, else the best fitting one
 * on this computer. Never a model elsewhere that the person did not choose.
 */
export function pickModel(
  models: readonly ChatModel[],
  current: string | null,
  chosen: string | null,
  shared: boolean,
): string | null {
  const usable = models.filter((model) => allowed(model, shared));
  // A chosen model that went is replaced by one on this computer or by none, never silently by
  // one elsewhere.
  const kept = current !== null && usable.some((model) => model.id === current);
  for (const wanted of current === null || kept ? [current, chosen] : []) {
    if (wanted !== null && usable.some((model) => model.id === wanted)) return wanted;
  }
  const rank = (model: ChatModel) =>
    FIT_ORDER[model.fit ?? "unknown"] * 2 + (model.loaded === true ? 0 : 1);
  const here = usable
    .filter((model) => groupOf(model) === "here" && model.fit !== "tooLarge")
    .sort((a, b) => rank(a) - rank(b));
  return here[0]?.id ?? null;
}

const UNAVAILABLE: Record<Unavailable, MessageKey> = {
  notInstalled: "chat.needsHangar",
  unreachable: "chat.needsHangar",
  outdated: "chat.outdated",
  busy: "chat.busy",
  refused: "chat.unavailable",
};

export function unavailableText(reason: Unavailable): MessageKey {
  return UNAVAILABLE[reason];
}

const FAILURES: Record<FailCode, MessageKey> = {
  unreachable: "chat.failUnreachable",
  "sign-in": "chat.failSignIn",
  "no-credit": "chat.failNoCredit",
  "rate-limited": "chat.failRateLimited",
  "too-long": "chat.tooLong",
  rejected: "chat.failRejected",
  outdated: "chat.failOutdated",
  "timed-out": "chat.failTimedOut",
  unsafe: "chat.failUnsafe",
  provider: "chat.failProvider",
};

const NOTHING = {
  empty: "chat.nothingEmpty",
  thinkingOnly: "chat.nothingThinking",
  emptyNote: "chat.nothingNote",
  tooBig: "chat.nothingTooBig",
} as const;

export function nothingText(why: keyof typeof NOTHING): MessageKey {
  return NOTHING[why];
}

export function failureText(code: FailCode | null): MessageKey {
  return (code === null ? undefined : FAILURES[code]) ?? "chat.failProvider";
}

export interface Problem {
  key: MessageKey;
  params?: Record<string, string | number> | undefined;
}

/** The sentence for a start that did not happen; `null` for started and for the question. */
export function startProblem(view: StartView): Problem | null {
  switch (view.status) {
    case "started":
    case "consent":
      return null;
    case "modelChanged":
      return { key: "chat.modelChanged" };
    case "cancelled":
      return null;
    case "localOnly":
      return { key: "chat.teamOnly" };
    case "modelGone":
      return { key: "chat.modelGone" };
    case "changed":
      return { key: "chat.notSaved" };
    case "tooLong":
      return { key: "chat.tooLong" };
    case "notDelivered":
      return { key: "chat.notDelivered" };
    case "busy":
      // With a time it is a used-up rate (per minute, for cloud models also per hour); the time
      // is only the earliest next try. Nothing retries on its own.
      return { key: view.retryMs === null ? "chat.busy" : "chat.busyLimit" };
    case "unavailable":
      return { key: unavailableText(view.reason) };
    default:
      return { key: "chat.unavailable" };
  }
}

/** "Images: 1, links: 2" for what a proposal would lose; `null` when nothing. */
export function lostText(t: Translate, lost: Lost): string | null {
  const parts = (
    [
      ["chat.lostImages", lost.images],
      ["chat.lostLinks", lost.links],
      ["chat.lostTasks", lost.tasks],
      ["chat.lostTicks", lost.ticks],
      ["chat.lostCode", lost.code],
    ] as const
  )
    .filter(([, count]) => count > 0)
    .map(([key, count]) => t(key, { count }));
  const gone = parts.length === 0 ? null : t("chat.lost", { what: parts.join(", ") });
  const all = [gone, lost.shrunk ? t("chat.lostShrunk") : null].filter((each) => each !== null);
  return all.length === 0 ? null : all.join("\n");
}
