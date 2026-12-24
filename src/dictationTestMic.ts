// The stand-in microphone of the window tests, in a module of its own: a mock of `./api` imports
// it, so it must not import anything that imports `./api`.

import { vi } from "vitest";

import type { DictationOutcome } from "./dictation";

/** The outcomes the next `take` hands out. */
export const waiting: DictationOutcome[] = [];

/** The dictation commands of `./api`, to spread into its mock. */
export const microphone = {
  startDictation: vi.fn(() => Promise.resolve(1)),
  stopDictation: vi.fn(() => Promise.resolve()),
  cancelDictation: vi.fn(() => Promise.resolve()),
  takeDictation: vi.fn(() => Promise.resolve(waiting.splice(0))),
};
