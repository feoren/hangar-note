// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  listSnippets: vi.fn(),
  createSnippet: vi.fn(),
  updateSnippet: vi.fn(),
  deleteSnippet: vi.fn(),
  restoreSnippet: vi.fn(),
}));
vi.mock("./api", async (actual) => ({ ...(await actual<typeof import("./api")>()), ...api }));

import { findButton, mount, press, type, unmount } from "./domTest";
import { SnippetsSection } from "./SnippetsSection";

const HI = { id: "1", key: "hi", text: "Hello" };

beforeEach(() => {
  api.listSnippets.mockResolvedValue({ snippets: [], newer: false });
  api.createSnippet.mockResolvedValue(HI);
  api.deleteSnippet.mockResolvedValue(null);
  api.restoreSnippet.mockResolvedValue(HI);
});

afterEach(() => {
  unmount();
  vi.resetAllMocks();
});

const alert = () => document.querySelector('[role="alert"]')?.textContent ?? "";

describe("text snippets in the settings", () => {
  it("offer the example and make nothing unasked", async () => {
    await mount(<SnippetsSection />);
    await press("Use this example");
    expect(api.createSnippet).not.toHaveBeenCalled();
    await press("Save");
    expect(api.createSnippet).toHaveBeenCalledWith("greet", "Best regards\n");
  });

  it("say what is wrong with a key before asking the backend", async () => {
    api.listSnippets.mockResolvedValue({ snippets: [HI], newer: false });
    const host = await mount(<SnippetsSection />);
    await press("New snippet");
    const key = host.querySelector("input");
    const text = host.querySelector("textarea");
    if (key === null || text === null) throw new Error("no form");
    type(text, "x");
    type(key, "a b");
    await press("Save");
    expect(alert()).toContain("letters");
    type(key, ";HI");
    await press("Save");
    expect(alert()).toContain("already");
    expect(api.createSnippet).not.toHaveBeenCalled();
  });

  it("delete with Undo", async () => {
    api.listSnippets.mockResolvedValueOnce({ snippets: [HI], newer: false });
    await mount(<SnippetsSection />);
    await press("Delete snippet ;hi");
    await press("Undo");
    expect(api.restoreSnippet).toHaveBeenCalledWith("1");
  });

  it("only show the list of a newer version", async () => {
    api.listSnippets.mockResolvedValue({ snippets: [HI], newer: true });
    const host = await mount(<SnippetsSection />);
    expect(host.textContent).toContain(";hi");
    expect(host.querySelector("button")).toBeNull();
    expect(findButton("New snippet")).toBeNull();
  });
});
