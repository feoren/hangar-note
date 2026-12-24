// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { QuickHit } from "./api";
import { createTranslator, I18nContext } from "./i18n";

const api = vi.hoisted(() => ({
  quickSearch: vi.fn<(query: string) => Promise<unknown>>(),
  openSearchHit: vi.fn<(hit: Pick<QuickHit, "folderKey" | "id" | "shared">) => Promise<unknown>>(),
  closeSearch: vi.fn<() => Promise<unknown>>(),
  windowReady: vi.fn<() => Promise<unknown>>(),
}));

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  quickSearch: api.quickSearch,
  openSearchHit: api.openSearchHit,
  closeSearch: api.closeSearch,
  windowReady: api.windowReady,
}));

const { QuickSearch } = await import("./SearchWindow");
const { SEARCH_DELAY_MS } = await import("./quickSearch");

const t = createTranslator("de");

const hit = (
  id: string,
  title: string,
  project: string | null = null,
  shared = false,
): QuickHit => ({
  folderKey: project === null ? "general" : "3f2a9c1e7b4d4e0f8a6c5b2d1e9f7a30",
  id,
  title,
  project,
  excerpt: `about ${title}`,
  updatedAt: 1,
  color: "sky",
  onDesktop: false,
  archived: false,
  shared,
});

const RECENT = [hit("a", "Einkauf"), hit("b", "Deploy", "atlas-web")];
const FOUND = [hit("c", "Release plan")];

let root: Root;
let container: HTMLDivElement;

async function settle(ms = 0) {
  await act(async () => {
    if (ms > 0) await new Promise((resolve) => setTimeout(resolve, ms));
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
        <QuickSearch look="hangar" />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  // The first answer (the notes changed last) comes after a timer of no delay.
  await settle(20);
}

function field(): HTMLInputElement {
  const input = container.querySelector<HTMLInputElement>('input[role="combobox"]');
  if (!input) throw new Error("no field");
  return input;
}

async function press(key: string) {
  await act(async () => {
    field().dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
    await Promise.resolve();
  });
  await settle();
}

async function type(value: string) {
  await act(async () => {
    // React reads the value through the prototype's setter, which a plain assignment bypasses.
    const descriptor = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    descriptor?.set?.call(field(), value);
    field().dispatchEvent(new Event("input", { bubbles: true }));
    await Promise.resolve();
  });
  await settle(SEARCH_DELAY_MS + 40);
}

function rows(): string[] {
  return [...container.querySelectorAll(".quick-search-title")].map((el) => el.textContent);
}

function chosen(): string | null | undefined {
  return container.querySelector('[role="option"][aria-selected="true"] .quick-search-title')
    ?.textContent;
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.quickSearch.mockImplementation((query) =>
    Promise.resolve(query.trim() === "" ? RECENT : query === "nichts" ? [] : FOUND),
  );
  api.openSearchHit.mockResolvedValue(null);
  api.closeSearch.mockResolvedValue(null);
  api.windowReady.mockResolvedValue(null);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.clearAllMocks();
});

describe("the quick search window (ADR 0017)", () => {
  it("shows the notes changed last with their level, then shows itself once", async () => {
    await render();
    expect(api.quickSearch).toHaveBeenCalledWith("");
    expect(container.textContent).toContain(t("search.recent"));
    expect(rows()).toEqual(["Einkauf", "Deploy"]);
    expect(container.textContent).toContain("Privat");
    expect(container.textContent).toContain("atlas-web");
    expect(chosen()).toBe("Einkauf");
    expect(api.windowReady).toHaveBeenCalledTimes(1);
    await type("rel");
    expect(api.windowReady).toHaveBeenCalledTimes(1);
  });

  it("searches what is typed and says so when nothing is found", async () => {
    await render();
    await type("rel");
    expect(api.quickSearch).toHaveBeenLastCalledWith("rel");
    expect(container.textContent).toContain(t("search.results"));
    expect(rows()).toEqual(["Release plan"]);
    await type("nichts");
    expect(container.textContent).toContain(t("search.none"));
  });

  it("marks a hit found only in an image's text (ADR 0051)", async () => {
    api.quickSearch.mockResolvedValue([{ ...hit("a", "Scan", null), fromImage: true }]);
    await render();
    const mark = container.querySelector(".quick-search-row .quick-search-desk");
    expect(mark?.getAttribute("title")).toBe(t("imageText.found"));
  });

  it("chooses with the arrows and opens the chosen note once with Enter", async () => {
    await render();
    await press("ArrowDown");
    expect(chosen()).toBe("Deploy");
    await press("ArrowDown");
    expect(chosen()).toBe("Einkauf");
    await press("ArrowUp");
    expect(chosen()).toBe("Deploy");
    await press("Enter");
    expect(api.openSearchHit).toHaveBeenCalledWith(
      expect.objectContaining({
        folderKey: "3f2a9c1e7b4d4e0f8a6c5b2d1e9f7a30",
        id: "b",
        shared: false,
      }),
    );
    await press("Enter");
    expect(api.openSearchHit).toHaveBeenCalledTimes(1);
  });

  it("opens a note with a click", async () => {
    await render();
    const option = container.querySelectorAll<HTMLElement>('[role="option"]')[1];
    await act(async () => {
      option?.click();
      await Promise.resolve();
    });
    expect(api.openSearchHit).toHaveBeenCalledWith(
      expect.objectContaining({
        folderKey: "3f2a9c1e7b4d4e0f8a6c5b2d1e9f7a30",
        id: "b",
        shared: false,
      }),
    );
  });

  it("marks a shared project note and opens it as one", async () => {
    await render();
    api.quickSearch.mockResolvedValue([hit("d", "Team plan", "atlas-web", true)]);
    await type("plan");
    expect(container.textContent).toContain("atlas-web · Geteilt");
    await press("Enter");
    expect(api.openSearchHit).toHaveBeenCalledWith(
      expect.objectContaining({ id: "d", shared: true }),
    );
  });

  it("marks an archived note in words and still opens it (ADR 0032)", async () => {
    await render();
    api.quickSearch.mockResolvedValue([{ ...hit("e", "Done plan"), archived: true }]);
    await type("done");
    expect(rows()).toEqual(["Done plan"]);
    expect(container.textContent).toContain(t("archive.mark"));
    await press("Enter");
    expect(api.openSearchHit).toHaveBeenCalledWith(expect.objectContaining({ id: "e" }));
  });

  it("closes with Escape", async () => {
    await render();
    await press("Escape");
    expect(api.closeSearch).toHaveBeenCalledTimes(1);
    expect(api.openSearchHit).not.toHaveBeenCalled();
  });

  it("says calmly when the search or the opening failed, and lets the person try again", async () => {
    api.quickSearch.mockRejectedValue("io");
    await render();
    expect(container.querySelector('[role="alert"]')?.textContent).toBe(t("search.failed"));
    expect(api.windowReady).toHaveBeenCalledTimes(1);
    api.quickSearch.mockResolvedValue(FOUND);
    api.openSearchHit.mockRejectedValueOnce("not-found");
    await type("rel");
    await press("Enter");
    expect(container.querySelector('[role="alert"]')?.textContent).toBe(t("search.failed"));
    await type("rele");
    await press("Enter");
    expect(api.openSearchHit).toHaveBeenCalledTimes(2);
  });
});

describe("the filter suggestions in the quick search (ADR 0025)", () => {
  const words = () =>
    [...container.querySelectorAll(".filter-suggestion-word")].map((el) => el.textContent);

  it("offers the filter words for the unfinished last word, described for a screen reader", async () => {
    await render();
    await type("plan is");
    expect(words()).toEqual(["is:pinned", "is:archived"]);
    expect(field().getAttribute("aria-expanded")).toBe("true");
    expect(field().getAttribute("aria-controls")).toContain(
      container.querySelector('[aria-label="' + t("search.suggestions") + '"]')?.id ?? "?",
    );
    const help = container.querySelector(
      `#${CSS.escape(field().getAttribute("aria-describedby") ?? "")}`,
    );
    expect(help?.textContent).toBe(t("search.filtersTip"));
    await type("plan ");
    expect(words()).toEqual([]);
  });

  it("takes a chosen word with Enter or Tab, and leaves Enter alone while none is chosen", async () => {
    await render();
    await type("is");
    // Nothing chosen: Enter still opens the first note.
    await press("Enter");
    expect(api.openSearchHit).toHaveBeenCalledTimes(1);
    expect(field().value).toBe("is");
    await press("ArrowDown");
    await press("ArrowDown");
    expect(
      container.querySelector('.filter-suggestion[aria-selected="true"]')?.textContent,
    ).toContain("is:archived");
    expect(field().getAttribute("aria-activedescendant")).toBe(
      container.querySelector('.filter-suggestion[aria-selected="true"]')?.id,
    );
    await press("Tab");
    expect(field().value).toBe("is:archived ");
    expect(words()).toEqual([]);
    expect(api.closeSearch).not.toHaveBeenCalled();
  });

  it("closes the list with Escape before it closes the window", async () => {
    await render();
    await type("has");
    expect(words()).toEqual(["has:tasks"]);
    await press("Escape");
    expect(words()).toEqual([]);
    expect(api.closeSearch).not.toHaveBeenCalled();
    await press("Escape");
    expect(api.closeSearch).toHaveBeenCalledTimes(1);
  });
});
