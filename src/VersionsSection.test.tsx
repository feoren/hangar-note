// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createTranslator, I18nContext } from "./i18n";

const api = vi.hoisted(() => ({
  deleteVersions: vi.fn(),
  setKeepVersions: vi.fn(),
  versionsSummary: vi.fn(),
}));
vi.mock("./api", () => api);

const { VersionsSection } = await import("./VersionsSection");

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;
const onKeepVersions = vi.fn();
const onFailed = vi.fn();

async function settle() {
  for (let i = 0; i < 10; i++) await Promise.resolve();
}

async function render(keepVersions: boolean | undefined) {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <VersionsSection
          keepVersions={keepVersions}
          language="de"
          onKeepVersions={onKeepVersions}
          onFailed={onFailed}
        />
      </I18nContext.Provider>,
    );
    await settle();
  });
}

function button(text: string): HTMLButtonElement | undefined {
  return Array.from(container.querySelectorAll("button")).find(
    (element) => element.textContent === text,
  );
}

async function click(element: HTMLElement | undefined) {
  await act(async () => {
    element?.click();
    await settle();
  });
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.versionsSummary.mockResolvedValue({ count: 3, bytes: 2_500_000 });
  api.setKeepVersions.mockImplementation((enabled: boolean) => Promise.resolve(enabled));
  api.deleteVersions.mockResolvedValue(3);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.clearAllMocks();
});

describe("earlier versions in the settings", () => {
  it("switches keeping them off without deleting what is kept", async () => {
    await render(true);
    const box = container.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(box?.checked).toBe(true);
    expect(container.textContent).toContain(t("settings.keepVersionsHint"));
    await click(box ?? undefined);
    expect(api.setKeepVersions).toHaveBeenCalledWith(false);
    expect(onKeepVersions).toHaveBeenCalledWith(false);
    expect(api.deleteVersions).not.toHaveBeenCalled();
  });

  it("says how many are kept and deletes them only after asking", async () => {
    await render(false);
    expect(container.textContent).toContain(
      t("settings.versionsKept", { count: "3", size: "2,5 MB" }),
    );
    await click(button(t("settings.deleteVersions")));
    expect(api.deleteVersions).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("settings.deleteVersionsAsk", { count: "3" }));
    await click(button(t("settings.deleteVersionsNo")));
    expect(button(t("settings.deleteVersions"))).toBeDefined();
    await click(button(t("settings.deleteVersions")));
    api.versionsSummary.mockResolvedValue({ count: 0, bytes: 0 });
    await click(button(t("settings.deleteVersionsYes")));
    expect(api.deleteVersions).toHaveBeenCalledTimes(1);
    expect(container.textContent).toContain(t("settings.versionsDeleted"));
    expect(button(t("settings.deleteVersions"))).toBeUndefined();
  });

  it("stays away with a backend that keeps no versions", async () => {
    await render(undefined);
    expect(container.textContent).toBe("");
    expect(api.versionsSummary).not.toHaveBeenCalled();
  });
});
