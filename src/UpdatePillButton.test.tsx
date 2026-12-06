// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { UpdateView } from "./api";
import { createTranslator, I18nContext } from "./i18n";
import { UpdatePillButton } from "./UpdatePillButton";

const api = vi.hoisted(() => ({
  getUpdateStatus: vi.fn<() => Promise<UpdateView>>(),
  installUpdate: vi.fn<() => Promise<null>>(),
}));

/** The backend's `update-changed` event, as the pill's window listens to it. */
const updates = vi.hoisted((): { handler: ((view: UpdateView) => void) | null } => ({
  handler: null,
}));

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  getUpdateStatus: api.getUpdateStatus,
  installUpdate: api.installUpdate,
  onUpdateChanged: vi.fn((handler: (view: UpdateView) => void) => {
    updates.handler = handler;
    return Promise.resolve(() => undefined);
  }),
}));

const t = createTranslator("de");
const BASE = { enabled: true, current: "0.6.0-200" } as const;
const AVAILABLE: UpdateView = { ...BASE, phase: "available", version: "0.7.0-210" };

let container: HTMLDivElement;
let root: Root;

async function render(view: UpdateView) {
  api.getUpdateStatus.mockResolvedValue(view);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <UpdatePillButton />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
}

function pill(): HTMLButtonElement | null {
  return container.querySelector<HTMLButtonElement>(".update-pill");
}

beforeEach(() => {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  api.installUpdate.mockReset();
  api.installUpdate.mockResolvedValue(null);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  updates.handler = null;
});

describe("the update pill", () => {
  it("shows while an update waits, named with its version and the restart", async () => {
    await render(AVAILABLE);
    const button = pill();
    expect(button?.textContent).toBe("Update");
    expect(button?.getAttribute("aria-disabled")).toBeNull();
    const hint = "Hangar Note 0.7.0-210 installieren. Die App startet danach neu.";
    expect(button?.title).toBe(hint);
    expect(button?.getAttribute("aria-label")).toBe(`Update: ${hint}`);
  });

  it("is not there without an update", async () => {
    await render({ ...BASE, phase: "upToDate" });
    expect(pill()).toBeNull();
  });

  it("goes when the update is gone, and comes when one is found", async () => {
    await render({ ...BASE, phase: "idle" });
    expect(pill()).toBeNull();
    await act(async () => {
      updates.handler?.(AVAILABLE);
      await Promise.resolve();
    });
    expect(pill()).not.toBeNull();
    await act(async () => {
      updates.handler?.({ ...BASE, phase: "upToDate" });
      await Promise.resolve();
    });
    expect(pill()).toBeNull();
  });

  it("installs on a click", async () => {
    await render(AVAILABLE);
    await act(async () => {
      pill()?.click();
      await Promise.resolve();
    });
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
  });

  it("is disabled with a passing light while the installation runs", async () => {
    await render({ ...BASE, phase: "installing", version: "0.7.0-210" });
    const button = pill();
    expect(button?.getAttribute("aria-disabled")).toBe("true");
    expect(button?.classList.contains("installing")).toBe(true);
    expect(button?.querySelector(".update-pill-fill")).not.toBeNull();
    expect(button?.title).toBe(t("update.installing"));
    button?.click();
    expect(api.installUpdate).not.toHaveBeenCalled();
  });

  it("keeps the keyboard focus after a press and while the installation runs", async () => {
    api.installUpdate.mockReturnValue(new Promise<null>(() => undefined));
    await render(AVAILABLE);
    const button = pill();
    if (!button) throw new Error("no pill");
    button.focus();
    await act(async () => {
      button.click();
      await Promise.resolve();
    });
    expect(button.getAttribute("aria-disabled")).toBe("true");
    expect(document.activeElement).toBe(button);
    await act(async () => {
      updates.handler?.({ ...BASE, phase: "installing", version: "0.7.0-210" });
      await Promise.resolve();
    });
    expect(document.activeElement).toBe(pill());
    await act(async () => {
      pill()?.click();
      await Promise.resolve();
    });
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
  });

  it("installs once on a double click, and can be pressed again once the call answers", async () => {
    let answer: (value: null) => void = () => undefined;
    api.installUpdate.mockReturnValueOnce(
      new Promise<null>((resolve) => {
        answer = resolve;
      }),
    );
    await render(AVAILABLE);
    await act(async () => {
      pill()?.click();
      pill()?.click();
      await Promise.resolve();
    });
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
    await act(async () => {
      answer(null);
      await Promise.resolve();
    });
    expect(pill()?.getAttribute("aria-disabled")).toBeNull();
    await act(async () => {
      pill()?.click();
      await Promise.resolve();
    });
    expect(api.installUpdate).toHaveBeenCalledTimes(2);
  });

  it("stays quiet when the installation does not start", async () => {
    api.installUpdate.mockRejectedValue(new Error("not-saved"));
    await render(AVAILABLE);
    await act(async () => {
      pill()?.click();
      await Promise.resolve();
    });
    expect(api.installUpdate).toHaveBeenCalledTimes(1);
    expect(pill()?.getAttribute("aria-disabled")).toBeNull();
  });
});
