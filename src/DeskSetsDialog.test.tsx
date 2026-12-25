// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { DeskSetsDialog } from "./DeskSetsDialog";

const api = vi.hoisted(() => ({
  listDeskSets: vi.fn(),
  saveDeskSet: vi.fn(),
  switchDeskSet: vi.fn(),
  updateDeskSet: vi.fn(),
  renameDeskSet: vi.fn(),
  deleteDeskSet: vi.fn(),
  restoreDeskSet: vi.fn(),
}));

vi.mock("./api", async (original) => ({ ...(await original<object>()), ...api }));

const work = { id: "a", name: "Work", count: 3 };

let root: Root;
let host: HTMLElement;

beforeEach(async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  api.listDeskSets.mockResolvedValue([work]);
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  await act(async () => {
    root.render(<DeskSetsDialog onClose={() => undefined} />);
    await Promise.resolve();
  });
});

afterEach(() => {
  act(() => {
    root.unmount();
  });
  document.body.replaceChildren();
  vi.resetAllMocks();
  vi.unstubAllGlobals();
});

const button = (label: string) => {
  const found = [...host.querySelectorAll("button")].find(
    (each) => (each.getAttribute("aria-label") ?? each.textContent) === label,
  );
  if (found === undefined) throw new Error(`no button ${label}`);
  return found;
};

const click = (label: string) =>
  act(async () => {
    button(label).click();
    await Promise.resolve();
  });

const said = () => host.querySelector('[role="status"]')?.textContent ?? "";

describe("DeskSetsDialog", () => {
  const report = (changed: object) => ({
    shown: 3,
    stayed: 0,
    missing: 0,
    failed: 0,
    ...changed,
  });

  it("shows a set with one click and says which notes stayed", async () => {
    api.switchDeskSet
      .mockResolvedValueOnce(report({}))
      .mockResolvedValueOnce(report({ stayed: 2 }));
    await click("Show Work");
    expect(api.switchDeskSet).toHaveBeenCalledWith("a");
    expect(said()).toContain("Work");
    await click("Show Work");
    expect(said()).toContain("2");
  });

  it("says what of a set is gone or did not open", async () => {
    api.switchDeskSet
      .mockResolvedValueOnce(report({ shown: 1, missing: 2, failed: 4 }))
      .mockResolvedValueOnce(report({ shown: 0, missing: 3 }));
    await click("Show Work");
    expect(said()).toContain("deleted or archived: 2");
    expect(said()).toContain("could not be opened: 4");
    await click("Show Work");
    expect(said()).toContain("Nothing was changed");
  });

  it("keeps the button and the focus through a rename", async () => {
    api.renameDeskSet.mockResolvedValue([{ ...work, name: "Office" }]);
    const field = host.querySelector<HTMLInputElement>(".sets-row input");
    if (field === null) throw new Error("no field");
    const show = button("Show Work");
    field.focus();
    field.value = "  Office ";
    await act(async () => {
      field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      await Promise.resolve();
    });
    expect(api.renameDeskSet).toHaveBeenCalledWith("a", "Office");
    expect(button("Show Office")).toBe(show);
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe("Office");
  });

  it("puts the stored name back after a refused rename", async () => {
    api.renameDeskSet.mockRejectedValue("set-exists");
    const field = host.querySelector<HTMLInputElement>(".sets-row input");
    if (field === null) throw new Error("no field");
    field.focus();
    field.value = "Home";
    await act(async () => {
      field.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
      await Promise.resolve();
    });
    expect(field.isConnected).toBe(true);
    expect(field.value).toBe("Work");
    expect(said()).not.toBe("");
  });

  it("takes a delete back with Undo", async () => {
    api.deleteDeskSet.mockResolvedValue([]);
    api.restoreDeskSet.mockResolvedValue([work]);
    await click("Delete the set Work");
    expect(host.querySelector(".sets-row")).toBeNull();
    await click("Undo");
    expect(api.restoreDeskSet).toHaveBeenCalledWith("a");
    expect(host.querySelector(".sets-row")).not.toBeNull();
  });

  it("deletes one set with a double click, not the next one too", async () => {
    const home = { id: "b", name: "Home", count: 1 };
    api.deleteDeskSet.mockResolvedValue([home]);
    await click("Delete the set Work");
    await click("Delete the set Home");
    expect(api.deleteDeskSet.mock.calls).toEqual([["a"]]);
  });

  it("says why a set was not saved", async () => {
    api.saveDeskSet.mockRejectedValue("set-empty");
    const field = host.querySelector<HTMLInputElement>(".sets-new input");
    if (field === null) throw new Error("no field");
    const setValue = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )?.set?.bind(field);
    await act(async () => {
      setValue?.("Home");
      field.dispatchEvent(new Event("input", { bubbles: true }));
      await Promise.resolve();
    });
    await click("Save desktop");
    expect(api.saveDeskSet).toHaveBeenCalledWith("Home");
    expect(said()).not.toBe("");
  });
});
