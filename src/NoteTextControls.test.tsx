// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createTranslator, I18nContext, type Language } from "./i18n";
import { NoteTextControls } from "./NoteTextControls";

const api = vi.hoisted(() => ({ setNoteTextSize: vi.fn((size: number) => Promise.resolve(size)) }));
vi.mock("./api", () => api);

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;
const saved = vi.fn();

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.setNoteTextSize.mockClear();
  saved.mockClear();
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => {
    root.unmount();
    await Promise.resolve();
  });
  document.body.replaceChildren();
  delete document.documentElement.dataset.noteFont;
  document.documentElement.style.removeProperty("--note-scale");
});

async function render(size: number, font?: "lora", language: Language = "en") {
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <NoteTextControls font={font} size={size} language={language} onSaved={saved} />
        <div className="cm-editor">
          <span id="text">text</span>
        </div>
        <button type="button" id="outside">
          x
        </button>
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
}

const scale = () => document.documentElement.style.getPropertyValue("--note-scale");

async function fire(target: EventTarget, event: Event) {
  await act(async () => {
    target.dispatchEvent(event);
    await Promise.resolve();
  });
}

const key = (value: string, code: string) =>
  new KeyboardEvent("keydown", {
    key: value,
    code,
    ctrlKey: true,
    bubbles: true,
    cancelable: true,
  });

const wheel = (deltaY: number, ctrlKey = true) => {
  const event = new WheelEvent("wheel", { deltaY, bubbles: true, cancelable: true });
  // happy-dom leaves the modifiers of a wheel event out.
  Object.defineProperty(event, "ctrlKey", { value: ctrlKey });
  return event;
};

function at(id: string): HTMLElement {
  const found = document.getElementById(id);
  if (!found) throw new Error(`${id} missing`);
  return found;
}

describe("NoteTextControls (ADR 0042)", () => {
  it("leaves the page as it is with the system's font at 100 percent", async () => {
    await render(100);
    expect(document.documentElement.dataset.noteFont).toBeUndefined();
    expect(scale()).toBe("");
  });

  it("applies the stored font and size", async () => {
    await render(150, "lora");
    expect(document.documentElement.dataset.noteFont).toBe("lora");
    expect(scale()).toBe("1.5");
  });

  it("steps with the keys and says the percentage", async () => {
    await render(100);
    const plus = key("+", "BracketRight");
    await fire(window, plus);
    expect(plus.defaultPrevented).toBe(true);
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(110);
    expect(saved).toHaveBeenLastCalledWith(110);
    expect(container.querySelector('[role="status"]')?.textContent).toBe(
      t("textSize.shown", { percent: "110%" }),
    );
    await render(110);
    await fire(window, key("-", "Slash"));
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(100);
    await render(150);
    await fire(window, key("0", "Digit0"));
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(100);
  });

  it.each([
    ["de", "110\u00a0%"],
    ["tr", "%110"],
    ["zh", "110%"],
  ] as const)("writes the percentage as %s does", async (language, percent) => {
    await render(100, undefined, language);
    await fire(window, key("+", "BracketRight"));
    expect(container.querySelector('[role="status"]')?.textContent).toBe(
      t("textSize.shown", { percent }),
    );
  });

  it("counts quick steps on from the size asked for, not from the one answered", async () => {
    api.setNoteTextSize.mockImplementation(() => new Promise<number>(() => undefined));
    await render(100);
    await fire(window, key("+", "BracketRight"));
    await fire(window, key("+", "BracketRight"));
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(125);
    expect(scale()).toBe("1.25");
    api.setNoteTextSize.mockImplementation((size: number) => Promise.resolve(size));
  });

  it("writes nothing beyond the last step", async () => {
    await render(250);
    await fire(window, key("+", "BracketRight"));
    expect(api.setNoteTextSize).not.toHaveBeenCalled();
  });

  it("takes Ctrl+wheel over note text, and never lets the WebView zoom", async () => {
    await render(100);
    const over = wheel(-100);
    await fire(at("text"), over);
    expect(over.defaultPrevented).toBe(true);
    expect(api.setNoteTextSize).toHaveBeenLastCalledWith(110);
    const beside = wheel(-100);
    await fire(at("outside"), beside);
    expect(beside.defaultPrevented).toBe(true);
    const plain = wheel(-100, false);
    await fire(at("text"), plain);
    expect(plain.defaultPrevented).toBe(false);
    expect(api.setNoteTextSize).toHaveBeenCalledTimes(1);
  });
});
