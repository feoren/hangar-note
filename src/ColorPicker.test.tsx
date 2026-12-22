// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ColorPicker, typedColor } from "./ColorPicker";
import { hexToHsl, hslToHex, isNoteColor, type CustomColor } from "./colors";
import { createTranslator, I18nContext } from "./i18n";

const t = createTranslator("en");

let root: Root;
let container: HTMLDivElement;

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => {
    root.unmount();
    await Promise.resolve();
  });
  container.remove();
});

async function render(
  onSave: (color: CustomColor) => Promise<unknown>,
  onClose: () => void,
  props: { initial?: CustomColor; taken?: CustomColor[] } = {},
) {
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <ColorPicker {...props} onSave={onSave} onClose={onClose} returnFocus={() => null} />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
}

const hexField = () => {
  const field = container.querySelector<HTMLInputElement>('input[type="text"]');
  if (!field) throw new Error("hex field missing");
  return field;
};

async function type(value: string) {
  await act(async () => {
    Reflect.set(HTMLInputElement.prototype, "value", value, hexField());
    hexField().dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
}

async function submit() {
  await act(async () => {
    container.querySelector("form")?.requestSubmit();
    await Promise.resolve();
  });
}

describe("typed colors", () => {
  it("takes six hex digits with or without #, and nothing else", () => {
    expect(typedColor(" #3366CC ")).toBe("#3366cc");
    expect(typedColor("3366cc")).toBe("#3366cc");
    for (const text of ["", "#36c", "red", "#3366cg", "#3366cc;", "url(x)", "var(--a)"]) {
      expect(typedColor(text), text).toBeNull();
      expect(isNoteColor(text), text).toBe(false);
    }
    expect(isNoteColor("#3366CC")).toBe(false);
  });

  it("converts between hex and hue and strength", () => {
    for (const hex of ["#3366cc", "#ff0000", "#808080", "#000000", "#ffffff"] as const) {
      const { h, s, l } = hexToHsl(hex);
      expect(hslToHex(h, s, l)).toBe(hex);
    }
  });
});

describe("the color picker", () => {
  it("names its controls, saves the typed color and closes", async () => {
    const onSave = vi.fn(() => Promise.resolve());
    const onClose = vi.fn();
    await render(onSave, onClose);
    for (const label of ["colorPicker.hue", "colorPicker.strength", "colorPicker.hex"] as const) {
      expect(container.textContent).toContain(t(label));
    }
    await type("#AA3366");
    await submit();
    expect(onSave).toHaveBeenCalledWith("#aa3366");
    expect(onClose).toHaveBeenCalled();
  });

  it("saves nothing that is no color, or that the palette has already", async () => {
    const onSave = vi.fn(() => Promise.resolve());
    await render(onSave, vi.fn(), { initial: "#111111", taken: ["#111111", "#222222"] });
    for (const value of ["#12", "#222222"]) {
      await type(value);
      await submit();
    }
    expect(onSave).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("colorPicker.exists"));
  });

  it("closes on Escape and stays open with a message when saving fails", async () => {
    const onClose = vi.fn();
    await render(() => Promise.reject(new Error("io")), onClose);
    await submit();
    expect(onClose).not.toHaveBeenCalled();
    expect(container.textContent).toContain(t("settings.failed"));
    await act(async () => {
      hexField().dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      await Promise.resolve();
    });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
