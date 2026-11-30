// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createTranslator, I18nContext } from "./i18n";
import type { NoteVersions, VersionRow } from "./versions";

const api = vi.hoisted(() => ({ listVersions: vi.fn(), readVersion: vi.fn() }));
vi.mock("./api", () => ({ listVersions: api.listVersions, readVersion: api.readVersion }));

const { privateVersions, VersionsPage } = await import("./VersionsPage");
type Source = Parameters<typeof VersionsPage>[0]["source"];

const t = createTranslator("de");
const target = { folder: { path: null }, id: "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5" };
const HOUR = 3_600_000;
const NOW = Date.UTC(2026, 10, 29, 12);

const row = (id: string, at: number, extra: Partial<VersionRow> = {}): VersionRow => ({
  id,
  at,
  kind: "edit",
  bytes: 10,
  preview: `Vorschau ${id}`,
  same: false,
  ...extra,
});

const answer = (extra: Partial<NoteVersions> = {}): NoteVersions => ({
  title: "Einkaufen",
  text: "# Einkaufen\nMilch",
  version: "v-now",
  onDesktop: false,
  enabled: true,
  versions: [
    row("now", NOW, { same: true }),
    row("older", NOW - 2 * HOUR, { kind: "cut" }),
    row("oldest", NOW - 30 * HOUR),
  ],
  ...extra,
});

let root: Root;
let container: HTMLDivElement;
const onBack = vi.fn();
const onRestore = vi.fn();
const onFromDesktop = vi.fn();

async function settle() {
  for (let i = 0; i < 10; i++) await Promise.resolve();
}

async function render(
  writable = true,
  source: Source = privateVersions(target),
  fromDesktop: (() => Promise<boolean>) | null = onFromDesktop,
) {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <VersionsPage
          source={source}
          language="de"
          now={NOW}
          writable={writable}
          onRestore={onRestore}
          onFromDesktop={fromDesktop}
          onBack={onBack}
        />
      </I18nContext.Provider>,
    );
    await settle();
  });
}

function button(text: string): HTMLButtonElement | undefined {
  return Array.from(container.querySelectorAll("button")).find(
    (element) => element.textContent === text,
  );
}

async function click(element: HTMLElement | undefined) {
  await act(async () => {
    element?.click();
    await settle();
  });
}

beforeEach(() => {
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  api.listVersions.mockResolvedValue(answer());
  api.readVersion.mockImplementation((_folder: unknown, _id: string, version: string) =>
    Promise.resolve(version === "older" ? "# Einkaufen\nMilch\nEier\nKäse" : "# Einkaufen"),
  );
  onRestore.mockResolvedValue("done");
  onFromDesktop.mockResolvedValue(true);
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  container.remove();
  vi.clearAllMocks();
});

describe("earlier versions", () => {
  it("lists the versions but the one equal to now, newest first, the newest chosen", async () => {
    await render();
    const rows = Array.from(container.querySelectorAll(".version-row"));
    expect(rows).toHaveLength(2);
    expect(rows[0]?.textContent).toContain("Vorschau older");
    expect(rows[0]?.textContent).toContain(t("versions.kindCut"));
    expect(rows[0]?.getAttribute("aria-current")).toBe("true");
    expect(rows[1]?.textContent).toContain("Vorschau oldest");
    expect(api.readVersion).toHaveBeenCalledWith(target.folder, target.id, "older");
  });

  it("shows a version's line without its Markdown marks", async () => {
    api.listVersions.mockResolvedValue(
      answer({
        versions: [
          row("older", NOW - 2 * HOUR, { preview: "Version **2.4.0** of `web`" }),
          row("oldest", NOW - 30 * HOUR, { preview: "- [ ] Freeze the main branch" }),
        ],
      }),
    );
    await render();
    const rows = Array.from(container.querySelectorAll(".version-preview"));
    expect(rows.map((each) => each.textContent)).toEqual([
      "Version 2.4.0 of web",
      "Freeze the main branch",
    ]);
  });

  it("shows what comes back against the text now, read only", async () => {
    await render();
    const back = Array.from(container.querySelectorAll("ins.diff-back")).map(
      (line) => line.textContent,
    );
    expect(back).toEqual(["Eier", "Käse"]);
    expect(container.querySelectorAll("del.diff-gone")).toHaveLength(0);
    expect(container.textContent).toContain(t("versions.backCount", { count: "2" }));
    expect(container.querySelector("textarea, [contenteditable]")).toBeNull();
    // Another version, another comparison: a line of the text now would go.
    await click(container.querySelectorAll<HTMLButtonElement>(".version-row")[1]);
    const gone = Array.from(container.querySelectorAll("del.diff-gone")).map(
      (line) => line.textContent,
    );
    expect(gone).toEqual(["Milch"]);
  });

  it("restores the chosen version against the version the page read", async () => {
    await render();
    await click(button(t("versions.restore")));
    expect(onRestore).toHaveBeenCalledTimes(1);
    expect(onRestore).toHaveBeenCalledWith(expect.objectContaining({ id: "older" }), "v-now");
  });

  it("loads again when the note changed meanwhile", async () => {
    onRestore.mockResolvedValue("changed");
    await render();
    await click(button(t("versions.restore")));
    expect(api.listVersions).toHaveBeenCalledTimes(2);
  });

  it("offers no restore on the desktop, only the way back into the notes area", async () => {
    api.listVersions.mockResolvedValue(answer({ onDesktop: true }));
    await render();
    expect(button(t("versions.restore"))).toBeUndefined();
    expect(container.textContent).toContain(t("versions.onDesktop"));
    await click(button(t("notes.backFromDesktop")));
    expect(onFromDesktop).toHaveBeenCalledTimes(1);
    expect(api.listVersions).toHaveBeenCalledTimes(2);
  });

  it("says why nothing is restored while read only or switched off", async () => {
    await render(false);
    expect(button(t("versions.restore"))).toBeUndefined();
    expect(container.textContent).toContain(t("versions.readOnly"));
    act(() => {
      root.unmount();
    });
    container.remove();
    api.listVersions.mockResolvedValue(answer({ enabled: false }));
    await render();
    expect(container.textContent).toContain(t("versions.off"));
    expect(button(t("versions.restore"))?.disabled).toBe(true);
  });

  it("explains an empty history and goes back with Escape", async () => {
    api.listVersions.mockResolvedValue(answer({ versions: [row("now", NOW, { same: true })] }));
    await render();
    expect(container.textContent).toContain(t("versions.empty"));
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
      await settle();
    });
    expect(onBack).toHaveBeenCalled();
  });

  it("shows a team's versions without a line and never restores one under an unknown old key", async () => {
    const read = vi.fn((version: string) =>
      Promise.resolve({ text: "# Einkaufen\nAlt", oldKey: version === "older" }),
    );
    const source: Source = {
      key: "shared\nnote",
      list: () =>
        Promise.resolve(
          answer({
            versions: [
              row("older", NOW - 2 * HOUR, { preview: null }),
              row("oldest", NOW - 30 * HOUR, { preview: null }),
            ],
          }),
        ),
      read,
    };
    await render(true, source, null);
    expect(container.querySelectorAll(".version-row")).toHaveLength(2);
    expect(container.querySelectorAll(".version-preview")).toHaveLength(0);
    expect(read).toHaveBeenCalledWith("older");
    expect(container.querySelector(".shared-old-key-line")?.textContent).toBe(t("versions.oldKey"));
    expect(button(t("versions.restore"))).toBeUndefined();
    // A version under the newest key comes back as any other.
    await click(container.querySelectorAll<HTMLButtonElement>(".version-row")[1]);
    expect(container.textContent).not.toContain(t("versions.oldKey"));
    await click(button(t("versions.restore")));
    expect(onRestore).toHaveBeenCalledWith(expect.objectContaining({ id: "oldest" }), "v-now");
    expect(api.listVersions).not.toHaveBeenCalled();
  });

  it("asks to close a shared note on the desktop there, since the page cannot", async () => {
    const source: Source = {
      key: "shared\nnote",
      list: () => Promise.resolve(answer({ onDesktop: true })),
      read: () => Promise.resolve({ text: "# Einkaufen", oldKey: false }),
    };
    await render(true, source, null);
    expect(container.textContent).toContain(t("versions.onDesktopShared"));
    expect(button(t("notes.backFromDesktop"))).toBeUndefined();
    expect(button(t("versions.restore"))).toBeUndefined();
  });

  it("offers to try again when the list cannot load", async () => {
    api.listVersions.mockRejectedValueOnce("io");
    await render();
    expect(container.textContent).toContain(t("versions.failed"));
    await click(button(t("notes.retry")));
    expect(container.querySelectorAll(".version-row")).toHaveLength(2);
  });
});
