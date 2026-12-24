// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createTranslator } from "./i18n";

const api = vi.hoisted(() => ({ openPrograms: vi.fn() }));
vi.mock("./api", () => api);

const { ProgramMenu } = await import("./ProgramMenu");

const t = createTranslator("de");
let root: Root;
let container: HTMLDivElement;

async function render(pinned: string | null, onPick: (file: string | null) => void) {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await act(async () => {
    root.render(<ProgramMenu t={t} pinned={pinned} onPick={onPick} />);
    await Promise.resolve();
  });
}

const item = (label: string) =>
  Array.from(container.querySelectorAll("button")).find((each) => each.textContent === label) ??
  null;

async function click(element: HTMLButtonElement | null) {
  await act(async () => {
    element?.click();
    await Promise.resolve();
    await Promise.resolve();
  });
}

afterEach(() => {
  act(() => {
    root.unmount();
  });
  document.body.replaceChildren();
});

describe("only with one program (ADR 0052)", () => {
  it("asks for the open programs when opened and picks one", async () => {
    api.openPrograms.mockResolvedValue([{ file: "excel.exe", name: "Microsoft Excel" }]);
    const onPick = vi.fn();
    await render(null, onPick);
    expect(api.openPrograms).not.toHaveBeenCalled();
    await click(item(t("program.menu")));
    expect(item(t("program.always"))?.getAttribute("aria-checked")).toBe("true");
    await click(item("Microsoft Excel"));
    expect(onPick).toHaveBeenCalledWith("excel.exe");
  });

  it("keeps the pinned program choosable while it is not running", async () => {
    api.openPrograms.mockResolvedValue([]);
    const onPick = vi.fn();
    await render("gone.exe", onPick);
    await click(item(t("program.menu")));
    expect(item("gone")?.getAttribute("aria-checked")).toBe("true");
    await click(item(t("program.always")));
    expect(onPick).toHaveBeenCalledWith(null);
  });

  it("says so when no program has a window", async () => {
    api.openPrograms.mockRejectedValue(new Error("none"));
    await render(null, vi.fn());
    await click(item(t("program.menu")));
    expect(container.textContent).toContain(t("program.none"));
  });
});
