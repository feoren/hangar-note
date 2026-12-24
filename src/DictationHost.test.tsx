// @vitest-environment happy-dom
// Words whose note was gone (DictationHost.tsx): how they get onto the clipboard, on the page of
// the locked notes and elsewhere.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { copyText } from "./clipboard";
import { DictationHost } from "./DictationHost";
import { createTranslator, I18nContext } from "./i18n";
import { offerSecretCopy } from "./lockedCopy";

const { dismissKept } = vi.hoisted(() => ({ dismissKept: vi.fn() }));
vi.mock("./clipboard", () => ({ copyText: vi.fn(() => Promise.resolve(true)) }));
vi.mock("./useDictation", () => ({
  dictation: { dismissKept, discard: vi.fn() },
  useDictationLevel: () => 0,
  useDictationView: () => ({ mode: "idle", anchor: null, problem: null, kept: "spoken words" }),
  useDictationWindow: () => undefined,
  useProblemTimeout: () => undefined,
}));

const t = createTranslator("en");
let host: HTMLDivElement;
let root: Root;
let stop: () => void = () => undefined;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.clearAllMocks();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => {
    root.render(
      <I18nContext.Provider value={t}>
        <DictationHost />
      </I18nContext.Provider>,
    );
  });
});
afterEach(() => {
  stop();
  stop = () => undefined;
  act(() => {
    root.unmount();
  });
  host.remove();
  vi.unstubAllGlobals();
});

const press = () =>
  act(async () => {
    document.querySelector<HTMLButtonElement>(".dictation-kept button")?.click();
    await Promise.resolve();
  });
const copyKey = () => {
  const words = document.querySelector(".dictation-kept-text");
  if (words === null) throw new Error("no words");
  window.getSelection()?.setBaseAndExtent(words, 0, words, words.childNodes.length);
  const event = new Event("copy", { bubbles: true, cancelable: true });
  words.dispatchEvent(event);
  return event.defaultPrevented;
};

it("copies as ever where no locked notes are open", async () => {
  expect(copyKey()).toBe(false);
  await press();
  expect(copyText).toHaveBeenCalledWith("spoken words");
  expect(dismissKept).toHaveBeenCalledTimes(1);
});

it("copies the way of the locked notes while they are open, by the keys as well", async () => {
  const copy = vi.fn(() => Promise.resolve(true));
  stop = offerSecretCopy(() => copy);
  expect(copyKey()).toBe(true);
  expect(copy.mock.calls).toEqual([["spoken words"]]);
  await press();
  expect(copy).toHaveBeenCalledTimes(2);
  expect(copyText).not.toHaveBeenCalled();
  expect(dismissKept).toHaveBeenCalledTimes(1);
});

it("keeps the words and says so when they were not copied", async () => {
  vi.mocked(copyText).mockResolvedValueOnce(false);
  await press();
  expect(dismissKept).not.toHaveBeenCalled();
  expect(document.querySelector(".dictation-kept")?.textContent).toContain(t("error.clipboard"));
  await press();
  expect(document.querySelector(".dictation-kept")?.textContent).not.toContain(
    t("error.clipboard"),
  );
});
