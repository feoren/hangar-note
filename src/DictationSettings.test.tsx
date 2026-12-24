// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DICTATION_OFF, type DictationStatus } from "./dictation";
import { createTranslator, I18nContext } from "./i18n";

const api = vi.hoisted(() => ({
  dictationStatus: vi.fn<() => Promise<unknown>>(),
  installDictationModel: vi.fn<(model: string) => Promise<unknown>>(),
  setDictationPrefs: vi.fn<(prefs: unknown) => Promise<unknown>>(),
  removeDictationModel: vi.fn<(model: string) => Promise<unknown>>(),
}));

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  ...api,
  onDictationStatus: () => Promise.resolve(() => undefined),
}));

const { DictationSettings } = await import("./DictationSettings");
const { DictationButton } = await import("./DictationButton");
const { dictation } = await import("./useDictation");

const t = createTranslator("de");

const status = (patch: Partial<DictationStatus> = {}): DictationStatus => ({
  state: { kind: "notInstalled" },
  models: [
    { id: "base", bytes: 59_707_625, installed: false, shared: false },
    { id: "small", bytes: 190_085_487, installed: false, shared: false },
  ],
  source: "huggingface.co",
  microphone: true,
  ...patch,
});

let root: Root;
let container: HTMLDivElement;

async function settle() {
  await act(async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}

async function show(answer: DictationStatus) {
  api.dictationStatus.mockResolvedValue(answer);
  act(() => {
    root.render(
      <I18nContext.Provider value={t}>
        <DictationSettings language="de" />
        <DictationButton />
      </I18nContext.Provider>,
    );
  });
  await settle();
}

const button = (name: string) =>
  [...container.querySelectorAll("button")].find((each) => each.textContent === name);

describe("the dictation settings", () => {
  beforeEach(() => {
    vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
    api.setDictationPrefs.mockImplementation((prefs) => Promise.resolve(prefs));
    api.installDictationModel.mockResolvedValue(null);
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
    act(() => {
      dictation.setPrefs({ ...DICTATION_OFF, enabled: true });
    });
  });

  afterEach(() => {
    act(() => {
      root.unmount();
    });
    container.remove();
    vi.clearAllMocks();
    vi.unstubAllGlobals();
  });

  it("downloads only after the question that names size and source", async () => {
    await show(status());
    act(() => {
      button(t("dictation.download"))?.click();
    });
    expect(api.installDictationModel).not.toHaveBeenCalled();
    expect(container.textContent).toContain("huggingface.co");
    expect(container.textContent).toContain("MB");
    act(() => {
      button(t("dictation.consentYes"))?.click();
    });
    await settle();
    expect(api.installDictationModel).toHaveBeenCalledWith("base");
  });

  it("says that there is no microphone instead of offering a download", async () => {
    await show(status({ microphone: false }));
    expect(container.textContent).toContain(t("dictation.noMicrophoneSetup"));
    expect(button(t("dictation.download"))).toBeUndefined();
  });

  it("offers no removal of Hangar's file", async () => {
    await show(
      status({
        state: { kind: "ready" },
        models: [{ id: "base", bytes: 59_707_625, installed: true, shared: true }],
      }),
    );
    expect(container.textContent).toContain(t("dictation.fromHangar"));
    expect(button(t("dictation.remove"))).toBeUndefined();
  });

  it("shows neither choices nor the microphone button while off", async () => {
    act(() => {
      dictation.setPrefs(DICTATION_OFF);
    });
    await show(status());
    expect(container.querySelector("select")).toBeNull();
    expect(container.querySelector(".dictation-button")).toBeNull();
  });
});
