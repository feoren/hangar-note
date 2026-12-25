// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Template, TodayTemplate } from "./api";
import { createTranslator, I18nContext } from "./i18n";

const api = vi.hoisted(() => ({
  listTemplates: vi.fn<() => Promise<unknown>>(),
  renameTemplate: vi.fn<(id: string, name: string) => Promise<unknown>>(),
  deleteTemplate: vi.fn<(id: string) => Promise<unknown>>(),
  restoreTemplate: vi.fn<(id: string) => Promise<unknown>>(),
}));

// The real error codes (errors.ts reads them); the commands are mocked.
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  listTemplates: api.listTemplates,
  renameTemplate: api.renameTemplate,
  deleteTemplate: api.deleteTemplate,
  restoreTemplate: api.restoreTemplate,
}));

const { TemplatesSection } = await import("./TemplatesSection");

const t = createTranslator("de");
const WEEK: Template = { id: "7e3a1c2b-0000-4000-8000-000000000001", name: "Woche", text: "# W" };
const BUG: Template = { id: "7e3a1c2b-0000-4000-8000-000000000002", name: "Fehler", text: "# F" };

let root: Root;
let container: HTMLDivElement;
let chosen: TodayTemplate[] = [];

async function settle() {
  await act(async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}

async function render() {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <TemplatesSection
          todayTemplate="blank"
          onTodayTemplate={(next) => {
            chosen.push(next);
          }}
        />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

function field(name: string): HTMLInputElement {
  const found = container.querySelector<HTMLInputElement>(
    `input[aria-label="${t("templates.nameOf", { name })}"]`,
  );
  if (!found) throw new Error(`field ${name} missing`);
  return found;
}

function button(label: string): HTMLButtonElement {
  const found = Array.from(container.querySelectorAll("button")).find(
    (element) => element.textContent === label || element.getAttribute("aria-label") === label,
  );
  if (!found) throw new Error(`button ${label} missing`);
  return found;
}

/** Types `value` into the field and presses `key` there. */
async function typeAndPress(input: HTMLInputElement, value: string, key: string) {
  await act(async () => {
    input.value = value;
    input.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    await Promise.resolve();
  });
  await settle();
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  chosen = [];
  api.listTemplates.mockResolvedValue([WEEK, BUG]);
  api.renameTemplate.mockImplementation((id: string, name: string) =>
    Promise.resolve({ id, name, text: "" }),
  );
  api.deleteTemplate.mockImplementation((id: string) => Promise.resolve({ id, position: 0 }));
  api.restoreTemplate.mockImplementation((id: string) =>
    Promise.resolve(id === WEEK.id ? WEEK : BUG),
  );
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.clearAllMocks();
});

describe("the templates in the settings (ADR 0015)", () => {
  it("say how to make one while there are none", async () => {
    api.listTemplates.mockResolvedValue([]);
    await render();
    expect(container.textContent).toContain(t("templates.empty"));
    expect(container.querySelector(".template-list")).toBeNull();
  });

  it("explain the placeholders in one quiet line, with or without templates (ADR 0025)", async () => {
    const hint = () => container.querySelector(".templates-placeholders")?.textContent;
    api.listTemplates.mockResolvedValue([]);
    await render();
    expect(hint()).toBe(t("templates.placeholdersHint"));
    expect(hint()).toContain("{{date}}");
    act(() => {
      root.unmount();
    });
    container.remove();
    api.listTemplates.mockResolvedValue([WEEK]);
    await render();
    expect(hint()).toBe(t("templates.placeholdersHint"));
  });

  it("rename with Enter, trimmed", async () => {
    await render();
    await typeAndPress(field("Woche"), "  Wochenplan ", "Enter");
    expect(api.renameTemplate).toHaveBeenCalledWith(WEEK.id, "Wochenplan");
    expect(field("Wochenplan").value).toBe("Wochenplan");
  });

  it("restore the name with Escape and leave an unchanged name alone", async () => {
    await render();
    const input = field("Woche");
    await typeAndPress(input, "Anders", "Escape");
    expect(input.value).toBe("Woche");
    await act(async () => {
      input.dispatchEvent(new FocusEvent("blur", { bubbles: true }));
      input.dispatchEvent(new FocusEvent("focusout", { bubbles: true }));
      await Promise.resolve();
    });
    await settle();
    expect(api.renameTemplate).not.toHaveBeenCalled();
  });

  it("show the stored name and why when a rename is refused", async () => {
    api.renameTemplate.mockRejectedValue("template-exists");
    await render();
    await typeAndPress(field("Woche"), "Fehler", "Enter");
    expect(api.renameTemplate).toHaveBeenCalledWith(WEEK.id, "Fehler");
    expect(field("Woche").value).toBe("Woche");
    expect(container.textContent).toContain(t("templates.exists"));
  });

  it("offer Undo after a delete, which restores by ID and reads the list again", async () => {
    await render();
    api.listTemplates.mockResolvedValue([BUG]);
    await act(async () => {
      button(t("templates.delete", { name: "Woche" })).click();
      await Promise.resolve();
    });
    await settle();
    expect(api.deleteTemplate).toHaveBeenCalledWith(WEEK.id);
    expect(container.textContent).toContain(t("templates.deleted", { name: "Woche" }));
    api.listTemplates.mockResolvedValue([WEEK, BUG]);
    const calls = api.listTemplates.mock.calls.length;
    await act(async () => {
      button(t("notes.undo")).click();
      await Promise.resolve();
    });
    await settle();
    expect(api.restoreTemplate).toHaveBeenCalledWith(WEEK.id);
    expect(api.listTemplates.mock.calls.length).toBe(calls + 1);
    expect(field("Woche").value).toBe("Woche");
    expect(container.textContent).not.toContain(t("templates.deleted", { name: "Woche" }));
  });

  it("lose one template to a double click, not the next one too", async () => {
    await render();
    for (const name of ["Woche", "Fehler"]) {
      await act(async () => {
        button(t("templates.delete", { name })).click();
        await Promise.resolve();
      });
      await settle();
    }
    expect(api.deleteTemplate.mock.calls).toEqual([[WEEK.id]]);
  });

  it("choose the start of a new note for today", async () => {
    await render();
    const select = container.querySelector("select");
    if (!select) throw new Error("select missing");
    expect(select.closest("label")?.textContent).toContain(t("templates.todayStart"));
    await act(async () => {
      select.value = "day-plan";
      select.dispatchEvent(new Event("change", { bubbles: true }));
      await Promise.resolve();
    });
    expect(chosen).toEqual(["day-plan"]);
  });
});
