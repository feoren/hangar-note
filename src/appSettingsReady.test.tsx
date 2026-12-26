// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, it, vi } from "vitest";

import type { SettingsView } from "./api";
import type { Language } from "./i18n";

const settings: SettingsView = {
  language: "de",
  theme: "light",
  newNoteColor: "lemon",
  colorNames: {},
  look: "hangar",
  autostart: false,
};

type Changed = () => void;
const changed = vi.hoisted(() => {
  const slot: { handler: Changed | null } = { handler: null };
  return slot;
});

vi.mock("./api", () => ({
  getSettings: vi.fn(() => Promise.resolve({ ...settings })),
  onSettingsChanged: vi.fn((handler: Changed) => {
    changed.handler = handler;
    return Promise.resolve(() => undefined);
  }),
  setTrayLabels: vi.fn(() => Promise.resolve(null)),
}));

const { useAppSettings } = await import("./appSettings");

describe("useAppSettings", () => {
  it("is ready only in the chosen language, even when the system's one has loaded", async () => {
    // The system speaks English, whose dictionary is always there; the setting says German.
    expect(navigator.language.startsWith("en")).toBe(true);
    const seen: Language[] = [];
    function Probe() {
      const app = useAppSettings();
      if (app.ready) seen.push(app.language);
      return null;
    }
    const container = document.createElement("div");
    const root = createRoot(container);
    await act(async () => {
      root.render(<Probe />);
      await Promise.resolve();
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(seen.length).toBeGreaterThan(0);
    expect(new Set(seen)).toEqual(new Set(["de"]));
    // Switched to French: German stays until French has loaded, never English in between.
    seen.length = 0;
    await act(async () => {
      // The event carries nothing: the window reads the settings again.
      settings.language = "fr";
      changed.handler?.();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(seen.at(-1)).toBe("fr");
    expect(seen.every((language) => language === "de" || language === "fr")).toBe(true);
    act(() => {
      root.unmount();
    });
  });

  it("puts the chosen spacing on the window at once, and nothing for normal", async () => {
    function Probe() {
      useAppSettings();
      return null;
    }
    const root = createRoot(document.createElement("div"));
    await act(async () => {
      root.render(<Probe />);
      await Promise.resolve();
    });
    for (const [density, attribute] of [
      ["compact", "compact"],
      ["airy", "airy"],
      ["normal", undefined],
    ] as const) {
      await act(async () => {
        settings.density = density;
        changed.handler?.();
        await new Promise((resolve) => setTimeout(resolve, 0));
      });
      expect(document.documentElement.dataset.density).toBe(attribute);
    }
    act(() => {
      root.unmount();
    });
  });
});
