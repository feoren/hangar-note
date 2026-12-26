// The backend commands of the questions over all notes (ADR 0070, `src-tauri/src/ask.rs`). The
// backend chooses the passages and sends only what it showed; a run is the window's chat run
// (chatApi.ts: `next`, `cancel`, `consent`).

import { invoke } from "@tauri-apps/api/core";

import { chatBackend } from "./chatApi";
import type { ChatBackend, Effort, StartView, Unavailable } from "./chatApi";

export interface Passage {
  /** The line of the note it starts at, from 0. */
  line: number;
  text: string;
}

export interface Source {
  /** Its number in the question; it stays when other notes are left out. */
  n: number;
  folderKey: string;
  path: string | null;
  id: string;
  title: string;
  project: string | null;
  archived: boolean;
  passages: Passage[];
  cut: boolean;
  matched: string[];
}

export interface Preview {
  token: number;
  sources: Source[];
  excluded: number[];
  /** The full text, message by message. */
  messages: { role: "system" | "user" | "assistant"; content: string }[];
  turns: number;
  more: number;
  partial: boolean;
  provider: string;
  cloud: boolean;
  network: boolean;
}

export type PrepareView =
  | ({ status: "ready" } & Preview)
  | { status: "nothing"; partial: boolean }
  | { status: "modelGone" | "modelChanged" | "cancelled" | "tooLong" }
  | { status: "busy"; retryMs: number | null }
  | { status: "unavailable"; reason: Unavailable };

export interface AskInput {
  question: string;
  model: string;
  target: string;
  includeArchive: boolean;
}

export interface AskBackend {
  prepare: (mark: number, input: AskInput) => Promise<PrepareView>;
  exclude: (token: number, excluded: number[]) => Promise<Preview | null>;
  start: (mark: number, token: number, effort: Effort | null) => Promise<StartView>;
  reset: () => Promise<unknown>;
  next: ChatBackend["next"];
  cancel: ChatBackend["cancel"];
  consent: ChatBackend["consent"];
}

export const askBackend: AskBackend = {
  prepare: (mark, input) => invoke<PrepareView>("ask_prepare", { mark, input }),
  exclude: (token, excluded) => invoke<Preview | null>("ask_exclude", { token, excluded }),
  start: (mark, token, effort) => invoke<StartView>("ask_start", { mark, token, effort }),
  reset: () => invoke("ask_reset"),
  next: chatBackend.next,
  cancel: chatBackend.cancel,
  consent: chatBackend.consent,
};
