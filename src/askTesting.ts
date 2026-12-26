// The backend of "Ask your notes" for the tests of the windows: made-up passages, and a model
// list with one model on this computer or in the cloud.
import { vi } from "vitest";

import type { AskBackend, Preview, PrepareView, Source } from "./askApi";
import type { ChatBackend, ModelsView, NextView, StartView } from "./chatApi";

export const askSource = (n: number, id: string, more: Partial<Source> = {}): Source => ({
  n,
  folderKey: "general",
  path: null,
  id,
  title: `Note ${id}`,
  project: null,
  archived: false,
  passages: [{ line: 2, text: `marker-${id}` }],
  cut: false,
  matched: [],
  ...more,
});

export const askPreview = (token: number, cloud: boolean, excluded: number[] = []): Preview => ({
  token,
  sources: [askSource(1, "a"), askSource(2, "b")],
  excluded,
  messages: [{ role: "user", content: "marker-full-text" }],
  turns: 0,
  more: 0,
  partial: false,
  provider: cloud ? "Cloud" : "Ollama",
  cloud,
  network: false,
});

export const askAnswer = (reply: string): NextView => ({
  state: "done",
  end: "finished",
  code: null,
  reply,
  text: null,
  incomplete: false,
  unchanged: false,
  nothing: null,
  lost: {
    images: 0,
    links: 0,
    tasks: 0,
    ticks: 0,
    code: 0,
    shrunk: false,
    added: [],
    more: 0,
  },
});

/** The backends of one window; `list` is what the model button reads. */
export function askHarness(cloud: boolean) {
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
    ],
    complete: true,
    chosen: "m",
    consents: [],
    providers: [],
    efforts: {},
  };
  const models = {
    models: vi.fn<ChatBackend["models"]>(() => Promise.resolve(list)),
    start: vi.fn(),
    next: vi.fn(),
    cancel: vi.fn(() => Promise.resolve()),
    consent: vi.fn(() => Promise.resolve()),
    startHangar: vi.fn(() => Promise.resolve()),
  };
  const backend = {
    prepare: vi.fn<AskBackend["prepare"]>(() =>
      Promise.resolve<PrepareView>({ status: "ready", ...askPreview(1, cloud) }),
    ),
    exclude: vi.fn<AskBackend["exclude"]>((token, excluded) =>
      Promise.resolve(askPreview(token + 1, cloud, excluded)),
    ),
    start: vi.fn<AskBackend["start"]>(() => Promise.resolve<StartView>({ status: "started" })),
    reset: vi.fn(() => Promise.resolve()),
    next: vi.fn<AskBackend["next"]>(() => Promise.resolve(askAnswer("Friday [1]"))),
    cancel: vi.fn(() => Promise.resolve()),
    consent: vi.fn(() => Promise.resolve()),
  };
  return { backend, models };
}
