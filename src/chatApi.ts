// The backend commands of the chat in a note (ADR 0050, `src-tauri/src/chat.rs`) and their
// answers. Every answer is read as `unknown` and checked; anything else counts as refused.

import { invoke } from "@tauri-apps/api/core";

import type { NoteFolder } from "./api";

/** The note the notes area asks about; a sticky note names none. */
export type ChatNote = { folder: NoteFolder; id: string } | { folderKey: string; id: string };

/** How thorough a model is asked to be, from the quickest to the most thorough. */
export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

export interface ChatProvider {
  id: string;
  name: string;
  place: "local" | "cloud";
  state: "ready" | "checking" | "notRunning" | "signIn" | "notInstalled" | "unsupported";
}

export interface ChatModel {
  id: string;
  name: string;
  source: string;
  place: "local" | "cloud";
  network: boolean;
  fit?: "good" | "slower" | "tooLarge" | "unknown" | undefined;
  loaded?: boolean | undefined;
  /** `false`: the server may cut a long note without a word. */
  lengthChecked?: boolean | undefined;
  /** Hangar's opaque name for where a text sent to it goes. */
  target: string;
  /** The `id` of its provider. */
  provider: string;
  /** One of the few to show first. */
  recommended: boolean;
  /** The levels it takes, ascending; there may be gaps. */
  efforts: Effort[];
  /** Absent where Hangar does not know it, also when there are levels. */
  defaultEffort?: Effort | undefined;
}

export type Unavailable = "notInstalled" | "unreachable" | "outdated" | "busy" | "refused";

export type ModelsView =
  | {
      status: "ok";
      models: ChatModel[];
      /** Every way Hangar knows, also those without models now, in display order. */
      providers: ChatProvider[];
      complete: boolean;
      truncated?: boolean | undefined;
      chosen: string | null;
      consents: string[];
      /** The level chosen last, by model. */
      efforts: Record<string, Effort>;
    }
  | { status: "unavailable"; reason: Unavailable };

export type StartView =
  | { status: "started" }
  | { status: "consent"; key: string; source: string; network: boolean }
  | { status: "localOnly" | "modelGone" | "modelChanged" | "cancelled" }
  | { status: "changed" | "tooLong" | "notDelivered" }
  | { status: "busy"; retryMs: number | null }
  | { status: "unavailable"; reason: Unavailable };

export type FailCode =
  | "unreachable"
  | "sign-in"
  | "no-credit"
  | "rate-limited"
  | "too-long"
  | "rejected"
  | "outdated"
  | "timed-out"
  | "unsafe"
  | "provider";

export interface Lost {
  images: number;
  links: number;
  tasks: number;
  ticks: number;
  code: number;
  /** Less than half of the text is left. */
  shrunk: boolean;
  /** Link targets the note did not have. */
  added: string[];
  /** How many more such targets there are. */
  more: number;
}

export type NextView =
  | { state: "writing"; reply: string; text: string | null; thinking: boolean }
  | {
      state: "done";
      end: "finished" | "length" | "cancelled" | "failed";
      code: FailCode | null;
      reply: string;
      text: string | null;
      incomplete: boolean;
      unchanged: boolean;
      nothing: "empty" | "thinkingOnly" | "emptyNote" | "tooBig" | null;
      lost: Lost;
    }
  | { state: "gone" | "lost" };

export interface ChatAsk {
  text: string;
  selection: [number, number] | null;
  model: string;
  /** The model's `target` as the window showed it. */
  target: string;
  /** `null`: the provider's own default. */
  effort: Effort | null;
  question: string;
  history: { question: string; answer: string }[];
  /** A proposal to refine instead of the note; the note itself stays what is compared. */
  draft: string | null;
}

export interface ChatBackend {
  models: () => Promise<ModelsView>;
  /** `mark` counts up with every start; a stop of a mark ends everything up to it. */
  start: (mark: number, note: ChatNote | null, ask: ChatAsk) => Promise<StartView>;
  next: (mark: number) => Promise<NextView>;
  cancel: (mark: number) => Promise<unknown>;
  /** Holds for the next start of this window; kept for good once that start went out. */
  consent: (key: string) => Promise<unknown>;
  startHangar: () => Promise<unknown>;
}

export const chatBackend: ChatBackend = {
  models: () => invoke<ModelsView>("chat_models"),
  start: (mark, note, ask) => invoke<StartView>("chat_start", { mark, note, ask }),
  next: (mark) => invoke<NextView>("chat_next", { mark }),
  cancel: (mark) => invoke("chat_cancel", { mark }),
  consent: (key) => invoke("chat_consent", { key }),
  startHangar: () => invoke("chat_start_hangar"),
};

/** Every agreement to send notes elsewhere is withdrawn; from the settings only. */
export const resetChatConsents = () => invoke("chat_reset_consents");
