// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it } from "vitest";

import { createTranslator } from "./i18n";
import { ImportDialog } from "./ImportDialog";
import type { ImportPreview, ImportState } from "./importFlow";
import type { Importer } from "./useImport";

const t = createTranslator("en");
const preview: ImportPreview = {
  token: "a1b2",
  folderName: "Vault",
  notes: 3,
  duplicates: 0,
  otherFiles: 0,
  cut: false,
  convertedLinks: 0,
  trimmedLinks: 0,
  keptLinks: 0,
  embeds: 0,
  clearedFrontMatter: 0,
  sticky: null,
  problems: [
    { path: "?", reason: "unreadable" },
    { path: "?", reason: "unreadable" },
  ],
  problemCount: 2,
};

let root: Root | null = null;
let container: HTMLDivElement;

function importer(state: ImportState): Importer {
  const nothing = () => undefined;
  return {
    state,
    open: nothing,
    openSticky: nothing,
    openStickyFile: nothing,
    start: nothing,
    stop: nothing,
    close: nothing,
  };
}

async function show(state: ImportState) {
  if (root === null) {
    container = document.createElement("div");
    document.body.append(container);
    root = createRoot(container);
  }
  const current = root;
  await act(async () => {
    current.render(<ImportDialog t={t} importer={importer(state)} target="Private" />);
    await Promise.resolve();
  });
}

const focused = () => document.activeElement?.textContent ?? "";
const buttons = () => [...container.querySelectorAll("button")].map((each) => each.textContent);

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  container.remove();
});

describe("ImportDialog (ADR 0029)", () => {
  it("puts the focus on the button each step offers, so Enter does it", async () => {
    await show({ kind: "previewing", stopping: false });
    expect(document.activeElement?.tagName).toBe("DIALOG");
    await show({ kind: "ready", preview });
    expect(focused()).toBe("Import");
    await show({ kind: "previewing", stopping: false });
    await show({ kind: "ready", preview: { ...preview, notes: 0 } });
    expect(focused()).toBe("Cancel");
    await show({
      kind: "done",
      outcome: {
        created: 3,
        total: 3,
        duplicates: 0,
        cancelled: false,
        problems: [],
        problemCount: 0,
      },
    });
    expect(focused()).toBe("Done");
  });

  it("offers only Cancel while notes are made, and does not focus it", async () => {
    await show({ kind: "ready", preview });
    await show({
      kind: "importing",
      preview,
      progress: { done: 1, total: 3 },
      stopping: false,
    });
    expect(buttons()).toEqual(["Cancel"]);
    expect(document.activeElement?.tagName).toBe("DIALOG");
  });

  it("offers Cancel while the folder is read, without the focus on it", async () => {
    await show({ kind: "previewing", stopping: false });
    expect(buttons()).toEqual(["Cancel"]);
    expect(document.activeElement?.tagName).toBe("DIALOG");
  });

  it("shows what a converted link or a removed front matter loses, only when it happens", async () => {
    await show({ kind: "ready", preview: { ...preview, convertedLinks: 4 } });
    expect(container.textContent).not.toContain("without their display text");
    expect(container.textContent).not.toContain("front matter");
    await show({
      kind: "ready",
      preview: { ...preview, convertedLinks: 4, trimmedLinks: 2, clearedFrontMatter: 3 },
    });
    expect(container.textContent).toContain("Of these, without their display text or section: 2");
    expect(container.textContent).toContain(
      "Tags, aliases or dates removed from the front matter: 3",
    );
  });

  it("keeps the folder name apart from its label", async () => {
    await show({ kind: "ready", preview });
    const name = container.querySelector(".import-facts bdi");
    expect(name?.textContent).toBe("Vault");
    expect(name?.parentElement?.textContent).toBe("Folder: Vault");
  });

  it("names Sticky Notes instead of a folder and counts what it leaves out", async () => {
    await show({
      kind: "ready",
      preview: { ...preview, sticky: { deleted: 2, withImages: 1, cleaned: 0 } },
    });
    const text = container.textContent;
    expect(text).toContain("From: Windows Sticky Notes");
    expect(text).not.toContain("Folder:");
    expect(text).toContain("Deleted in Sticky Notes, skipped: 2");
    expect(text).toContain("Notes with images (the images are not imported): 1");
    expect(text).not.toContain("control characters");
    expect(text).toContain("Sticky Notes stays as it is.");
  });

  it("calls the left out notes of Sticky Notes notes, not files", async () => {
    await show({ kind: "ready", preview });
    expect(container.textContent).toContain("Skipped files: 2");
    await show({
      kind: "ready",
      preview: { ...preview, sticky: { deleted: 0, withImages: 0, cleaned: 0 } },
    });
    expect(container.textContent).toContain("Skipped notes: 2");
    expect(container.textContent).not.toContain("Skipped files");
  });

  it("says that Sticky Notes is read while its copy is made", async () => {
    await show({ kind: "previewing", stopping: false, sticky: true });
    expect(container.textContent).toContain("Reading Sticky Notes");
  });

  it("offers to choose the file only when Sticky Notes was not found", async () => {
    await show({ kind: "failed", error: "import.error.stickyNotFound" });
    expect(buttons()).toEqual(["", "Choose file …", "Done"]);
    await show({ kind: "failed", error: "import.error.unsupported" });
    expect(buttons()).toEqual(["", "Done"]);
  });

  it("lists problems that show the same path", async () => {
    await show({ kind: "ready", preview });
    expect(container.querySelectorAll(".import-problems li")).toHaveLength(2);
  });

  it("says how to bring in a cloud folder when cloud files were left out, and only then", async () => {
    const hint = t("import.cloudHint");
    await show({ kind: "ready", preview });
    expect(container.textContent).not.toContain(hint);
    await show({
      kind: "ready",
      preview: { ...preview, problems: [{ path: "Vault/a.md", reason: "link" }], problemCount: 1 },
    });
    expect(container.textContent).toContain(hint);
  });
});
