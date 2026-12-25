// What the window for choosing a model shows (ADR 0050), without the window: the models by
// provider, the few to show first, the search, the providers that are not ready, and how
// thorough a model is asked to be.

import type { ChatModel, ChatProvider, Effort } from "./chatApi";
import { allowed, groupOf, type ModelGroup } from "./chatRules";
import type { MessageKey } from "./i18n";

export interface ModelSection {
  /** Holds from one answer to the next; a provider's `id` counts within one answer only. */
  key: string;
  name: string;
  /** Where a text sent to its models goes. */
  group: ModelGroup;
  /** Shown at once: the recommended models and the one in use. */
  front: ChatModel[];
  /** Behind "All models". */
  rest: ChatModel[];
}

/** From here on a list is searched rather than read. */
const SEARCH_FROM = 12;
/** Shown of a provider that recommends nothing. */
const FEW = 4;
/** So few are shown at once: a button to reach them would take as much room. */
const NOT_WORTH_HIDING = 2;

const GROUP_ORDER: Record<ModelGroup, number> = { here: 0, network: 1, cloud: 2 };

export function searchable(models: readonly ChatModel[], shared: boolean): boolean {
  return models.filter((model) => allowed(model, shared)).length > SEARCH_FROM;
}

/**
 * The models a note may be sent to, by provider: those on this computer first, then in Hangar's
 * order. A provider with models here and on another computer is two sections, so each heading
 * says one place. `pinned` is the model in use when the window opened: always among the first,
 * and it stays there, so no row moves under the pointer after a choice.
 */
export function modelSections(
  models: readonly ChatModel[],
  providers: readonly ChatProvider[],
  options: { shared: boolean; pinned: string | null; query: string },
): ModelSection[] {
  const { shared, pinned } = options;
  const words = options.query.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const names = new Map(providers.map((each) => [each.id, each.name]));
  const ranks = new Map(providers.map((each, index) => [each.id, index]));
  const sections = new Map<string, { id: string; section: ModelSection; all: ChatModel[] }>();
  for (const model of models) {
    if (!allowed(model, shared)) continue;
    const name = names.get(model.provider) ?? model.source;
    const text = `${model.name} ${model.source} ${name}`.toLocaleLowerCase();
    if (!words.every((word) => text.includes(word))) continue;
    const group = groupOf(model);
    const key = `${group}/${model.provider}`;
    const known = sections.get(key);
    if (known) known.all.push(model);
    else {
      const section = { key, name, group, front: [], rest: [] };
      sections.set(key, { id: model.provider, section, all: [model] });
    }
  }
  const rank = (id: string) => ranks.get(id) ?? providers.length;
  return [...sections.values()]
    .sort(
      (a, b) =>
        GROUP_ORDER[a.section.group] - GROUP_ORDER[b.section.group] || rank(a.id) - rank(b.id),
    )
    .map(({ section, all }, index, sorted) => {
      const key = `${section.group}/${section.name}`;
      const twins = sorted.slice(0, index).filter(({ section: { group, name } }) => {
        return `${group}/${name}` === key;
      }).length;
      return {
        ...section,
        key: twins === 0 ? key : `${key}/${String(twins)}`,
        ...split(all, pinned, words.length > 0),
      };
    });
}

function split(all: ChatModel[], pinned: string | null, everything: boolean) {
  const none = !all.some((model) => model.recommended);
  const first = (model: ChatModel, index: number) =>
    model.id === pinned || (none ? index < FEW : model.recommended);
  const front = all.filter(first);
  if (everything || all.length - front.length <= NOT_WORTH_HIDING) return { front: all, rest: [] };
  return { front, rest: all.filter((model, index) => !first(model, index)) };
}

const WAITING: Partial<Record<ChatProvider["state"], MessageKey>> = {
  ready: "chat.stateNoModels",
  checking: "chat.stateChecking",
  notRunning: "chat.stateNotRunning",
  signIn: "chat.stateSignIn",
};

/** The providers that offer nothing now, with the sentence that says why. */
export function waitingProviders(
  models: readonly ChatModel[],
  providers: readonly ChatProvider[],
  shared: boolean,
): { id: string; name: string; text: MessageKey }[] {
  const offering = new Set(models.map((model) => model.provider));
  return providers.flatMap(({ id, name, place, state }) => {
    // A cloud provider is no program on this computer that could be started.
    const text = state === "notRunning" && place === "cloud" ? "chat.stateOffline" : WAITING[state];
    if (text === undefined || offering.has(id) || (shared && place === "cloud")) return [];
    return [{ id, name, text }];
  });
}

export const EFFORT_NAME: Record<Effort, MessageKey> = {
  low: "chat.effortLow",
  medium: "chat.effortMedium",
  high: "chat.effortHigh",
  xhigh: "chat.effortXhigh",
  max: "chat.effortMax",
};

/** The levels chosen in this window by model; `null`: the provider's own default. */
export type EffortChoices = Readonly<Record<string, Effort | null>>;

/** The levels to choose from; `null` is "Default", offered only where Hangar names none. */
export function effortSteps(model: ChatModel): (Effort | null)[] {
  if (model.efforts.length < 2) return [];
  return model.defaultEffort === undefined ? [null, ...model.efforts] : model.efforts;
}

/**
 * The level a question to `model` goes with: the one chosen here, else the one chosen last, else
 * the model's default. `null` without a level to name: the provider decides, and nothing is
 * claimed about it.
 */
export function effortFor(
  model: ChatModel,
  chosen: EffortChoices,
  remembered: Readonly<Record<string, Effort>>,
): Effort | null {
  const steps = effortSteps(model);
  const own = Object.hasOwn(chosen, model.id) ? chosen[model.id] : remembered[model.id];
  for (const each of [own, model.defaultEffort]) {
    if (each !== undefined && steps.includes(each)) return each;
  }
  return null;
}

/**
 * The question after a click on a ready suggestion: it takes the place of nothing or of another
 * suggestion, and is added to words the person typed.
 */
export function withIdea(question: string, idea: string, ideas: readonly string[]): string {
  const typed = question.trim();
  return typed === "" || ideas.includes(typed) ? idea : `${typed}\n${idea}`;
}

/** How long a run has been going, as `m:ss`; nothing in the first seconds. */
export function elapsedText(ms: number): string | null {
  const seconds = Math.floor(ms / 1_000);
  if (seconds < 3) return null;
  return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
}

/** The room a button leaves the window that belongs to it. */
const EDGE = 8;
const GAP = 4;
const WIDTH = 380;
const TALLEST = 560;
/** Room for lists that can still grow: behind "All models" or once a provider is ready. */
const ROOMY = 380;
/** Less room than this above the button: the window covers the button instead. */
const LOWEST = 260;

/** Where the window stands: above its button, never moving while its list grows. */
export function pickerBox(
  anchor: { left: number; top: number },
  view: { width: number; height: number },
  natural: number,
  grows: boolean,
): { left: number; bottom: number; width: number; height: number } {
  const width = Math.min(WIDTH, view.width - 2 * EDGE);
  const above = anchor.top - GAP - EDGE;
  const covers = above < LOWEST;
  const room = Math.min(TALLEST, covers ? view.height - 2 * EDGE : above);
  return {
    left: Math.max(EDGE, Math.min(anchor.left, view.width - width - EDGE)),
    bottom: covers ? EDGE : view.height - anchor.top + GAP,
    width,
    height: Math.min(room, grows ? Math.max(natural, ROOMY) : natural),
  };
}
