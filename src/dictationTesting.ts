// For tests of the windows that write dictated words: a stand-in for the backend behind the one
// `dictation` of the window.

import { act } from "react";
import { expect } from "vitest";

import { DICTATION_OFF, type DictationOutcome } from "./dictation";
import { waiting } from "./dictationTestMic";
import { dictation } from "./useDictation";

async function settle() {
  await act(async () => {
    for (let i = 0; i < 20; i++) await Promise.resolve();
  });
}

/** Dictation on and a recording running for the note the window offers. */
export async function speak() {
  await act(async () => {
    dictation.setPrefs({ ...DICTATION_OFF, enabled: true });
    expect(dictation.press()).toBe(true);
    await Promise.resolve();
  });
  await settle();
}

/** The backend's answer for that recording. */
export async function heard(outcome: DictationOutcome) {
  waiting.push(outcome);
  await act(async () => {
    await dictation.collect();
  });
  await settle();
}

/** Nothing left over for the next test. */
export function forgetDictation() {
  waiting.length = 0;
  act(() => {
    dictation.discard();
    dictation.dismissKept();
    dictation.dismissProblem();
    dictation.forget();
  });
}
