// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createAskController, type AskController } from "./askController";
import { AskPage } from "./AskPage";
import { askAnswer, askHarness, askPreview } from "./askTesting";
import { createTranslator, I18nContext } from "./i18n";

const t = createTranslator("en");

let root: Root;
let container: HTMLElement;
let controller: AskController;
let harness: ReturnType<typeof askHarness>;
const onOpen = vi.fn();
const onSave = vi.fn();
const onBack = vi.fn();

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  Element.prototype.scrollIntoView = vi.fn();
});
afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.clearAllMocks();
});

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 10)));

async function mount() {
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <AskPage controller={controller} canSave onOpen={onOpen} onSave={onSave} onBack={onBack} />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

async function open(cloud: boolean, prepare?: (h: ReturnType<typeof askHarness>) => void) {
  harness = askHarness(cloud);
  prepare?.(harness);
  controller = createAskController(harness.backend, harness.models, { pause: 0 });
  container = document.createElement("div");
  document.body.append(container);
  await mount();
}

function element(selector: string, at = 0): HTMLElement {
  const found = container.querySelectorAll<HTMLElement>(selector)[at];
  if (!found) throw new Error(`nothing at ${selector}`);
  return found;
}
function field(): HTMLTextAreaElement {
  const found = element(".chat-input");
  if (!(found instanceof HTMLTextAreaElement)) throw new Error("no question field");
  return found;
}
const all = (selector: string) => [...container.querySelectorAll<HTMLElement>(selector)];
const button = (name: string) => {
  const found = all("button").find(
    (each) => each.textContent === name || each.getAttribute("aria-label") === name,
  );
  if (!found) throw new Error(`no button ${name}`);
  return found;
};
const click = async (element: HTMLElement) => {
  element.focus();
  await act(async () => {
    element.click();
    await Promise.resolve();
  });
  await settle();
};
const type = async (text: string) => {
  await act(async () => {
    Reflect.set(HTMLTextAreaElement.prototype, "value", text, field());
    field().dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
};
const press = async (element: Element, key: string, init: KeyboardEventInit = {}) => {
  await act(async () => {
    element.dispatchEvent(
      new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...init }),
    );
    await Promise.resolve();
  });
  await settle();
};
const ask = async (text = "When?") => {
  await type(text);
  await press(field(), "Enter");
};
const send = () => button(t("ask.sendTo", { name: "Cloud" }));
const card = () => container.querySelector(".ask-review");

describe("the passages before they are sent", () => {
  it("show the question, the destination and every passage", async () => {
    await open(true);
    await ask();
    expect(card()?.querySelector(".ask-asked")?.textContent).toBe("When?");
    expect(card()?.textContent).toContain(t("chat.groupCloudHint"));
    expect(card()?.textContent).toContain("marker-a");
    expect(card()?.textContent).toContain("marker-b");
    expect(card()?.textContent).toContain("marker-full-text");
    expect(harness.backend.start).not.toHaveBeenCalled();
  });

  it("leave a note out, and nothing goes without one", async () => {
    await open(true, (h) => {
      h.backend.exclude.mockImplementation((token, excluded) =>
        Promise.resolve(askPreview(token + 1, true, excluded)),
      );
    });
    await ask();
    const box = (at: number) => element(".ask-review input[type=checkbox]", at);
    await click(box(0));
    expect(harness.backend.exclude).toHaveBeenLastCalledWith(1, [1]);
    await click(box(1));
    expect(send().getAttribute("aria-disabled")).toBe("true");
    await click(send());
    expect(harness.backend.start).not.toHaveBeenCalled();
  });

  it("keep a message above the buttons and the focus on the button", async () => {
    await open(true, (h) => {
      h.backend.start.mockResolvedValue({ status: "busy", retryMs: null });
    });
    await ask();
    await click(send());
    expect(card()?.querySelector(".ask-actions .ask-problem")).not.toBeNull();
    expect(document.activeElement).toBe(send());
  });

  it("stay shown while consent is asked, and yes sends", async () => {
    await open(true, (h) => {
      h.backend.start.mockResolvedValueOnce({
        status: "consent",
        key: "cloud:Cloud",
        source: "Cloud",
        network: false,
      });
    });
    await ask();
    await click(send());
    expect(card()?.textContent).toContain("marker-a");
    expect(card()?.querySelector('[role="alertdialog"]')).not.toBeNull();
    await click(button(t("chat.consentYes")));
    expect(harness.backend.consent).toHaveBeenCalledWith("cloud:Cloud");
    expect(container.querySelector(".ask-reply")?.textContent).toContain("Friday");
    expect(document.activeElement).toBe(field());
  });

  it("send nothing when consent is declined", async () => {
    await open(true, (h) => {
      h.backend.start.mockResolvedValueOnce({
        status: "consent",
        key: "cloud:Cloud",
        source: "Cloud",
        network: false,
      });
    });
    await ask();
    await click(send());
    await click(element('[role="alertdialog"] button'));
    expect(harness.backend.consent).not.toHaveBeenCalled();
    expect(card()).not.toBeNull();
  });
});

describe("an answer", () => {
  it("comes without a card from a model on this computer, the focus back in the field", async () => {
    let release = () => {};
    await open(false, (h) => {
      h.backend.start.mockReturnValue(
        new Promise(
          (resolve) =>
            (release = () => {
              resolve({ status: "started" });
            }),
        ),
      );
    });
    await ask();
    expect(card()).toBeNull();
    await act(async () => {
      release();
      await Promise.resolve();
    });
    await settle();
    expect(card()).toBeNull();
    expect(document.activeElement).toBe(field());
  });

  it("opens a note from its number, its title and a passage", async () => {
    await open(false);
    await ask();
    await click(element(".ask-cite"));
    await click(element(".ask-open"));
    await click(element("button.ask-passage"));
    expect(onOpen).toHaveBeenCalledTimes(3);
    expect(onOpen.mock.calls[0]).toEqual([
      expect.objectContaining({ id: "a" }),
      { line: 2, text: "marker-a" },
    ]);
  });

  it("shows the cited notes and folds the others away", async () => {
    await open(false);
    await ask();
    expect(all(".ask-turn > .ask-sources .ask-open").map((each) => each.textContent)).toEqual([
      "1Note a",
    ]);
    expect(container.querySelector(".ask-others")?.textContent).toContain("Note b");
  });

  it("leaves a link or an image as text", async () => {
    await open(false, (h) => {
      h.backend.next.mockResolvedValue(
        askAnswer("![x](marker.png) <img src=y> [z](https://example.invalid)"),
      );
    });
    await ask();
    expect(container.querySelector(".ask-reply")?.querySelector("img, a, button")).toBeNull();
    expect(container.querySelector(".ask-reply")?.textContent).toContain("![x](marker.png)");
  });

  it("is stopped", async () => {
    await open(false, (h) => {
      h.backend.next.mockResolvedValue({
        state: "writing",
        reply: "Fri",
        text: null,
        thinking: false,
      });
    });
    await ask();
    expect(container.querySelector(".ask-turn > .ask-sources")).toBeNull();
    await click(button(t("chat.stop")));
    expect(container.textContent).toContain(t("ask.stopped"));
    expect(document.activeElement).toBe(field());
  });
});

describe("what cannot be asked", () => {
  it("says that nothing was found, without advising a ticked archive", async () => {
    await open(false, (h) => {
      h.backend.prepare.mockResolvedValue({ status: "nothing", partial: false });
    });
    await ask();
    expect(container.textContent).toContain(t("ask.nothing"));
    expect(container.textContent).toContain(t("ask.nothingHint"));
    await click(element(".ask-archive input"));
    await ask();
    expect(container.textContent).not.toContain(t("ask.nothingHint"));
    expect(container.textContent).toContain(t("ask.nothingHintArchived"));
  });

  it("offers to start Hangar", async () => {
    await open(false, (h) => {
      h.models.models.mockResolvedValue({ status: "unavailable", reason: "unreachable" });
    });
    expect(button(t("chat.startHangar"))).toBeDefined();
  });

  it("says that there is no model", async () => {
    await open(false, (h) => {
      h.models.models.mockResolvedValue({
        status: "ok",
        models: [],
        complete: true,
        chosen: null,
        consents: [],
        providers: [],
        efforts: {},
      });
    });
    expect(container.textContent).toContain(t("chat.noModels"));
  });
});

describe("the keys and the draft", () => {
  it("Escape takes one step, nothing while an input method composes", async () => {
    await open(true);
    await type("When?");
    await press(field(), "Enter", { isComposing: true });
    expect(harness.backend.prepare).not.toHaveBeenCalled();
    // eslint-disable-next-line @typescript-eslint/no-deprecated
    await press(field(), "Enter", { keyCode: 229 });
    expect(harness.backend.prepare).not.toHaveBeenCalled();
    await press(field(), "Enter");
    await press(field(), "Escape", { isComposing: true });
    expect(card()).not.toBeNull();
    await press(field(), "Escape");
    expect(card()).toBeNull();
    expect(onBack).not.toHaveBeenCalled();
    await press(field(), "Escape");
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it("keeps the draft while another page shows", async () => {
    await open(false);
    await type("half a question");
    act(() => {
      root.unmount();
    });
    await mount();
    expect(field().value).toBe("half a question");
  });
});

describe("a further question", () => {
  /** The classes of what was scrolled into sight since `watch`. */
  let seen: string[] = [];
  const scrolled = () => seen;
  const watch = () => {
    seen = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      seen.push(this.className);
    };
  };

  it("comes into sight while it is looked for", async () => {
    await open(false);
    await ask();
    harness.backend.prepare.mockReturnValue(new Promise(() => {}));
    watch();
    await ask("And where?");
    const pending = container.querySelector(".ask-pending");
    expect(pending?.querySelector(".ask-question")?.textContent).toBe("And where?");
    expect(pending?.textContent).toContain(t("ask.searching"));
    expect(scrolled()).toContain("ask-pending");
  });

  it("comes into sight when nothing is found", async () => {
    await open(false);
    await ask();
    harness.backend.prepare.mockResolvedValue({ status: "nothing", partial: false });
    watch();
    await ask("And where?");
    const pending = container.querySelector(".ask-pending");
    expect(pending?.textContent).toContain("And where?");
    expect(pending?.textContent).toContain(t("ask.nothing"));
    expect(scrolled()).toContain("ask-pending");
  });

  it("brings Start Hangar fully into sight", async () => {
    await open(false);
    await ask();
    harness.backend.prepare.mockResolvedValue({ status: "unavailable", reason: "unreachable" });
    watch();
    await ask("And where?");
    expect(button(t("chat.startHangar"))).toBeDefined();
    expect(scrolled().at(-1)).toBe("ask-card ask-hangar");
  });

  it("comes into sight with a message without a card", async () => {
    await open(false);
    await ask();
    harness.backend.prepare.mockResolvedValue({ status: "tooLong" });
    watch();
    await ask("And where?");
    expect(container.querySelector(".ask-pending")?.textContent).toContain(t("ask.tooMuch"));
    expect(scrolled()).toContain("ask-pending");
  });

  it("keeps the dots and says so while a model on this computer starts", async () => {
    await open(false, (h) => {
      h.backend.start.mockReturnValue(new Promise(() => {}));
    });
    await ask();
    expect(card()).toBeNull();
    expect(container.querySelector(".ask-pending .chat-dots")).not.toBeNull();
    expect(container.querySelector(".ask-pending")?.textContent).toContain(t("ask.writing"));
    expect(container.querySelector('[role="status"]')?.textContent).toBe(t("ask.writing"));
  });

  it("keeps the focus on the archive box during the search", async () => {
    await open(false, (h) => {
      h.backend.prepare.mockReturnValue(new Promise(() => {}));
    });
    await ask();
    const box = element(".ask-archive input");
    expect(box.hasAttribute("disabled")).toBe(false);
    expect(box.getAttribute("aria-disabled")).toBe("true");
    await click(box);
    expect(controller.get().includeArchive).toBe(false);
  });
});

describe("the card", () => {
  it("names the model beside its provider", async () => {
    await open(true);
    await ask();
    expect(card()?.querySelector("h2")?.textContent).toContain("Cloud \u00b7 m");
  });
});
