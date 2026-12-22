// @vitest-environment happy-dom
// The page of one shared note (ADR 0021, 0024): "Untick all" in its "..." menu only while a task is
// ticked, and the copy button of code blocks handed to every editor the page creates.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { copyText } from "./clipboard";
import type { EditorOptions } from "./editor";
import { createTranslator, I18nContext } from "./i18n";
import type { SharedEditing, SharedNote, SharedSession } from "./sharedNotes";
import type { NotesModel } from "./useNotesArea";

const ID = "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
const VERSION = "a".repeat(64);

function note(text: string): SharedNote {
  return {
    id: ID,
    title: "Plan",
    text,
    version: VERSION,
    createdAt: 1,
    updatedAt: 2,
    oldKey: false,
  };
}

vi.mock("./clipboard", () => ({ copyText: vi.fn(() => Promise.resolve(true)) }));
vi.mock("./useHangar", () => ({ useHangarInstalled: () => ({ installed: false, refresh: noop }) }));
vi.mock("./useNotesArea", () => ({ PLATFORM: "windows" }));

function noop(): void {
  return undefined;
}

const editor = vi.hoisted(() => {
  const state: { options: EditorOptions[]; unticked: number } = { options: [], unticked: 0 };
  return state;
});

vi.mock("./editor", () => ({
  createNoteEditor: (parent: HTMLElement, options: EditorOptions) => {
    editor.options.push(options);
    const content = document.createElement("div");
    content.className = "cm-content";
    parent.append(content);
    return {
      focus: vi.fn(),
      format: vi.fn(),
      load: vi.fn(),
      setLineNumbers: vi.fn(),
      untickAll: () => {
        editor.unticked += 1;
        return 1;
      },
      destroy: () => {
        content.remove();
      },
    };
  },
}));

const { SharedPage } = await import("./SharedPage");

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;
let typed = "";

/** A session that remembers the text, as the real one does for `text()`. */
function fakeSession(start: SharedEditing, text: string): SharedSession {
  typed = text;
  return {
    change: (next) => {
      typed = next;
    },
    flush: () => Promise.resolve(true),
    current: () => start,
    text: () => typed,
    renameTo: () => Promise.resolve(),
    refresh: () => Promise.resolve(null),
    dispose: noop,
  };
}

const sharedApi = {
  openedId: ID,
  changed: 0,
  read: vi.fn(),
  reread: vi.fn(),
  startSession: vi.fn(),
  endSession: vi.fn(),
  colorOf: vi.fn(() => "mint"),
};

/**
 * The page reads only these members of the model; the rest of the notes area is not under test.
 * The guard checks at run time exactly the members the page reads, not the whole `NotesModel`: a
 * member the page starts to read later is undefined here until it is added to the guard.
 */
function isUsedModel(value: unknown): value is NotesModel {
  if (typeof value !== "object" || value === null) return false;
  return (
    "t" in value &&
    typeof value.t === "function" &&
    "shownScopeLabel" in value &&
    typeof value.shownScopeLabel === "string" &&
    "backToNotes" in value &&
    typeof value.backToNotes === "function" &&
    "openSharedColors" in value &&
    typeof value.openSharedColors === "function" &&
    "imagesOnlyPrivate" in value &&
    typeof value.imagesOnlyPrivate === "function" &&
    "shared" in value &&
    typeof value.shared === "object" &&
    value.shared !== null
  );
}

const imagesOnlyPrivate = vi.fn();

function model(): NotesModel {
  const partial = {
    t,
    shownScopeLabel: "Project",
    backToNotes: noop,
    openSharedColors: noop,
    imagesOnlyPrivate,
    shared: sharedApi,
  };
  if (!isUsedModel(partial)) throw new Error("model incomplete");
  return partial;
}

async function settle() {
  await act(async () => {
    for (let i = 0; i < 8; i++) await Promise.resolve();
  });
}

async function render(text: string) {
  sharedApi.read.mockResolvedValue(note(text));
  sharedApi.startSession.mockImplementation((read: SharedNote) =>
    fakeSession(
      { id: read.id, title: read.title, version: read.version, oldKey: read.oldKey },
      read.text,
    ),
  );
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  const shown = model();
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <SharedPage m={shown} />
      </I18nContext.Provider>,
    );
    await Promise.resolve();
  });
  await settle();
}

async function type(text: string) {
  const latest = editor.options[editor.options.length - 1];
  if (!latest) throw new Error("editor missing");
  await act(async () => {
    latest.onChange(text);
    await Promise.resolve();
  });
}

async function press(element: HTMLElement) {
  await act(async () => {
    element.click();
    await Promise.resolve();
  });
  await settle();
}

async function openMenu() {
  const button = container.querySelector<HTMLButtonElement>("[aria-haspopup=menu][aria-expanded]");
  if (!button) throw new Error("menu button missing");
  await press(button);
}

function menuLabels(): (string | null)[] {
  return Array.from(container.querySelectorAll('[role="menuitem"]')).map(
    (each) => each.textContent,
  );
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  sharedApi.endSession.mockReturnValue(undefined);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  editor.options = [];
  editor.unticked = 0;
  typed = "";
  vi.clearAllMocks();
});

describe("untick all on the shared note page (ADR 0024)", () => {
  it("is missing from the menu while no task is ticked", async () => {
    await render("Plan\n- [ ] Milk\n- [ ] Bread");
    await openMenu();
    // The menu is open and shows its other entries.
    expect(menuLabels()).toContain(t("notes.delete"));
    expect(menuLabels()).not.toContain(t("tasks.untickAll"));
  });

  it("appears once a task is ticked and unticks through the editor exactly once", async () => {
    await render("Plan\n- [ ] Milk");
    await type("Plan\n- [x] Milk\n- [ ] Bread");
    await openMenu();
    const item = Array.from(container.querySelectorAll<HTMLElement>('[role="menuitem"]')).find(
      (each) => each.textContent === t("tasks.untickAll"),
    );
    if (!item) throw new Error("untick all missing");
    await press(item);
    expect(editor.unticked).toBe(1);
  });

  it("is offered for a note that opens with a ticked task", async () => {
    await render("Plan\n- [x] Milk");
    await openMenu();
    expect(menuLabels()).toContain(t("tasks.untickAll"));
  });
});

describe("code blocks on the shared note page", () => {
  it("hands the copy button to every editor run", async () => {
    await render("Plan\n```\ncode\n```");
    expect(editor.options).toHaveLength(1);
    const options = editor.options[0];
    expect(options?.codeCopy).toEqual({
      label: t("code.copy"),
      copied: t("code.copied"),
      copy: copyText,
    });
    expect(options?.lineNumbers).toBe(true);
    // Hidden characters (ADR 0024) are named in the window's language.
    expect(options?.hiddenChar?.("U+202E")).toBe(t("code.hiddenChar", { code: "U+202E" }));
  });

  it("hands it again when another note opens in the page", async () => {
    await render("Plan\nfirst");
    const other = "2c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5";
    sharedApi.openedId = other;
    sharedApi.read.mockResolvedValue({ ...note("Other\nsecond"), id: other });
    const shown = model();
    await act(async () => {
      root.render(
        <I18nContext.Provider value={t}>
          <SharedPage m={shown} />
        </I18nContext.Provider>,
      );
      await Promise.resolve();
    });
    await settle();
    sharedApi.openedId = ID;
    expect(editor.options).toHaveLength(2);
    for (const options of editor.options) {
      expect(options.codeCopy?.copy).toBe(copyText);
      expect(options.codeCopy?.label).toBe(t("code.copy"));
    }
  });
});

describe("images on the shared note page (ADR 0038)", () => {
  it("are refused with the notes area's notice", async () => {
    await render("Plan");
    editor.options[0]?.onImageRefused?.();
    expect(editor.options[0]?.images).toBeUndefined();
    expect(imagesOnlyPrivate).toHaveBeenCalledTimes(1);
  });
});
