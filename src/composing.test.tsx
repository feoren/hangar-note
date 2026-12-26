// @vitest-environment happy-dom
// An Escape that ends a composition (Japanese, Chinese) belongs to the input method alone: no
// dialog, popover or page may close on it.

import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ModelButton } from "./ChatModelPicker";
import { ColorPicker } from "./ColorPicker";
import { DeskSetsDialog } from "./DeskSetsDialog";
import { createTranslator, I18nContext } from "./i18n";
import { LockedDialog } from "./LockedDialog";
import { CleanupPage } from "./CleanupPage";
import { LaterPage } from "./LaterPage";
import { MergeDialog } from "./MergeDialog";
import { SharedCodeDialog } from "./SharedCodeDialog";
import { leavesPage } from "./shortcuts";
import { SnippetsSection } from "./SnippetsSection";
import { TaskBoard } from "./TaskBoardView";
import { Trash } from "./Trash";

const api = vi.hoisted(() => ({
  listDeskSets: vi.fn(() => Promise.resolve([{ id: "a", name: "Work", count: 3 }])),
  listTrash: vi.fn(() => Promise.resolve([])),
  listNotes: vi.fn(() => Promise.resolve([])),
  listSnippets: vi.fn(() => Promise.resolve({ snippets: [], newer: false })),
  cleanupScan: vi.fn(() =>
    Promise.resolve({ empty: [], duplicates: [], old: [], cut: false, cancelled: false }),
  ),
  cleanupCancel: vi.fn(() => Promise.resolve(null)),
}));

vi.mock("./api", async (original) => ({ ...(await original<object>()), ...api }));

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
  document.body.replaceChildren();
  vi.clearAllMocks();
});

const render = (node: ReactNode) =>
  act(async () => {
    root.render(<I18nContext.Provider value={t}>{node}</I18nContext.Provider>);
    await Promise.resolve();
  });

/** Escape on `target`; says whether the browser's own answer (a dialog's close) was stopped. */
async function escape(target: Element | Window, composing: boolean): Promise<boolean> {
  const event = new KeyboardEvent("keydown", {
    key: "Escape",
    isComposing: composing,
    bubbles: true,
    cancelable: true,
  });
  await act(async () => {
    target.dispatchEvent(event);
    await Promise.resolve();
  });
  return event.defaultPrevented;
}

function field(selector: string): Element {
  const found = document.querySelector(selector);
  if (found === null) throw new Error(`missing ${selector}`);
  return found;
}

/** A composing Escape on a field of a native dialog is stopped there and closes nothing. */
async function staysOpen(selector: string, onClose: ReturnType<typeof vi.fn>) {
  expect(await escape(field(selector), true)).toBe(true);
  expect(onClose).not.toHaveBeenCalled();
}

describe("Escape that ends a composition", () => {
  it("does not close the color picker", async () => {
    const onClose = vi.fn();
    await render(
      <ColorPicker onSave={() => Promise.resolve()} onClose={onClose} returnFocus={() => null} />,
    );
    await staysOpen('input[type="text"]', onClose);
    await escape(field('input[type="text"]'), false);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("does not close the dialog of the locked notes", async () => {
    const onClose = vi.fn();
    await render(
      <LockedDialog
        ask={{ is: "bringBack", scope: "general" }}
        onYes={() => undefined}
        onClose={onClose}
      />,
    );
    await staysOpen("input", onClose);
    await escape(field("input"), false);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("does not close the dialog of the shared notes' code", async () => {
    const onClose = vi.fn();
    await render(
      <SharedCodeDialog
        mode="unlock"
        folderKey="general"
        project="shop"
        t={t}
        label="copy"
        untitled="Untitled"
        onDone={() => undefined}
        onAccept={() => undefined}
        onClose={onClose}
      />,
    );
    await staysOpen("input", onClose);
    await escape(field("input"), false);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("does not close the desk sets", async () => {
    const onClose = vi.fn();
    await render(<DeskSetsDialog onClose={onClose} />);
    const inputs = document.querySelectorAll("input");
    expect(inputs.length).toBeGreaterThan(0);
    for (const input of inputs) {
      expect(await escape(input, true)).toBe(true);
    }
    expect(onClose).not.toHaveBeenCalled();
  });

  it("does not close the list of chat models", async () => {
    await render(
      <ModelButton
        offered={{
          status: "ok",
          models: [],
          providers: [],
          complete: true,
          chosen: null,
          consents: [],
          efforts: {},
        }}
        modelId={null}
        effort={null}
        shared={false}
        hidden={false}
        onChoose={() => undefined}
        onEffort={() => undefined}
        onLook={() => undefined}
        onDone={() => undefined}
      />,
    );
    await act(async () => {
      container.querySelector("button")?.click();
      await Promise.resolve();
    });
    await escape(field(".chat-picker"), true);
    expect(document.querySelector(".chat-picker")).not.toBeNull();
    await escape(field(".chat-picker"), false);
    expect(document.querySelector(".chat-picker")).toBeNull();
  });

  it("does not leave a page", async () => {
    const onBack = vi.fn();
    await render(
      <Trash
        folders={[{ path: null }]}
        mixed={false}
        language="en"
        now={0}
        theme="light"
        writable
        projectLabel={() => ""}
        onRestore={() => Promise.resolve(undefined)}
        onBack={onBack}
      />,
    );
    await escape(window, true);
    expect(onBack).not.toHaveBeenCalled();
    await escape(window, false);
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it("does not leave the notes for later or the clean-up page", async () => {
    const shared = {
      folders: [{ path: null }],
      language: "en" as const,
      theme: "light" as const,
      writable: true,
      refresh: 0,
      projectLabel: () => "",
      onOpen: () => undefined,
    };
    for (const page of ["later", "cleanup"] as const) {
      const onBack = vi.fn();
      await render(
        page === "later" ? (
          <LaterPage
            {...shared}
            mixed={false}
            onBringBack={() => undefined}
            onChangeDay={() => undefined}
            onBack={onBack}
          />
        ) : (
          <CleanupPage
            {...shared}
            release={() => Promise.resolve(true)}
            onChanged={() => undefined}
            onBack={onBack}
          />
        ),
      );
      await escape(window, true);
      expect(onBack, page).not.toHaveBeenCalled();
      await escape(window, false);
      expect(onBack, page).toHaveBeenCalledTimes(1);
    }
  });

  it("does not close the dialog that merges notes", async () => {
    const onClose = vi.fn();
    await render(
      <MergeDialog
        t={t}
        titles={["One", "Two"]}
        place="General"
        onMerge={() => undefined}
        onClose={onClose}
      />,
    );
    await staysOpen('input[type="text"]', onClose);
    expect(await escape(field('input[type="text"]'), false)).toBe(false);
  });

  it("keeps the words of a new snippet", async () => {
    await render(<SnippetsSection />);
    const button = [...document.querySelectorAll("button")].find((each) =>
      each.textContent.includes(t("snippets.new")),
    );
    await act(async () => {
      button?.click();
      await Promise.resolve();
    });
    await escape(field(".snippet-form textarea"), true);
    expect(document.querySelector(".snippet-form")).not.toBeNull();
    await escape(field(".snippet-form textarea"), false);
    expect(document.querySelector(".snippet-form")).toBeNull();
  });

  it("keeps the card being typed on the task board, as does its Enter", async () => {
    const onChange = vi.fn(() => true);
    await render(
      <TaskBoard
        t={t}
        platform="windows"
        text="- [ ] Milk"
        writable
        due={(date) => date}
        onChange={onChange}
        onRepeated={() => undefined}
        onHistory={() => undefined}
        onClose={() => undefined}
      />,
    );
    await act(async () => {
      document.querySelector<HTMLButtonElement>(".board-add")?.click();
      await Promise.resolve();
    });
    const input = field(".board-field");
    if (input instanceof HTMLInputElement) input.value = "Bread";
    await escape(input, true);
    await act(async () => {
      input.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          isComposing: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      await Promise.resolve();
    });
    expect(field(".board-field")).toBe(input);
    expect(onChange).not.toHaveBeenCalled();
    await escape(input, false);
    expect(document.querySelector(".board-field")).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });

  it("is told apart for every page that Escape leaves", () => {
    const event = { key: "Escape", defaultPrevented: false, isComposing: false, keyCode: 27 };
    expect(leavesPage(event)).toBe(true);
    expect(leavesPage({ ...event, isComposing: true })).toBe(false);
    // eslint-disable-next-line @typescript-eslint/no-deprecated
    expect(leavesPage({ ...event, keyCode: 229 })).toBe(false);
    expect(leavesPage({ ...event, defaultPrevented: true })).toBe(false);
    expect(leavesPage({ ...event, key: "a" })).toBe(false);
  });
});
