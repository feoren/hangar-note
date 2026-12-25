// A chat for the tests of the windows: a backend whose answers ask for consent, so a question
// waits (a test may change them), and the editor's side of the chat for their stand-in editors.
import { vi } from "vitest";

export const chatStandIn = {
  chatBegin: () => ({ text: "", selection: null }),
  chatShow: () => undefined,
  chatKeep: () => false,
  chatEnd: () => undefined,
  chatWatch: () => () => undefined,
  chatUnselect: () => undefined,
  pendingImages: () => null,
  chatWritable: () => true,
};

export const waitingChat = {
  chatBackend: {
    models: vi.fn<() => Promise<unknown>>(() =>
      Promise.resolve({
        status: "ok",
        models: [
          {
            id: "far",
            name: "m",
            source: "OpenAI",
            place: "cloud",
            network: false,
            target: "t",
            provider: "openai",
            recommended: true,
            efforts: [],
          },
        ],
        complete: true,
        chosen: "far",
        consents: [],
        providers: [{ id: "openai", name: "OpenAI", place: "cloud", state: "ready" }],
        efforts: {},
      }),
    ),
    start: vi.fn<() => Promise<unknown>>(() =>
      Promise.resolve({
        status: "consent",
        key: "cloud:OpenAI",
        source: "OpenAI",
        network: false,
      }),
    ),
    next: vi.fn<() => Promise<unknown>>(),
    cancel: vi.fn(() => Promise.resolve()),
    consent: vi.fn(() => Promise.resolve()),
    startHangar: vi.fn(() => Promise.resolve()),
  },
};

/** Asks the open chat a question, as a person types it. */
export async function askChat(container: Element, act: (work: () => Promise<void>) => unknown) {
  const field = container.querySelector<HTMLTextAreaElement>(".chat-input");
  if (field === null) throw new Error("no chat input");
  await act(async () => {
    // Past React's own tracking of the field, so the change is noticed.
    Reflect.set(HTMLTextAreaElement.prototype, "value", "Change it", field);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
  await act(async () => {
    field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await new Promise((resolve) => setTimeout(resolve, 10));
  });
}
