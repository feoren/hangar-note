// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

const loaded = vi.hoisted(() => ({ note: 0, label: "hub" }));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ label: loaded.label }),
}));
// The settings never answer: whatever is loaded now was asked for at the start.
vi.mock("./appSettings", () => ({
  useAppSettings: () => ({ settings: null, ready: false }),
}));
vi.mock("./hubSession", () => ({ restoreSession: () => Promise.resolve() }));
vi.mock("./NoteWindow", () => {
  loaded.note += 1;
  return { NoteWindow: () => null };
});

async function start(label: string): Promise<number> {
  vi.resetModules();
  loaded.note = 0;
  loaded.label = label;
  document.body.innerHTML = '<div id="root"></div>';
  await import("./main");
  await new Promise((resolve) => setTimeout(resolve, 20));
  return loaded.note;
}

describe("the start of a window", () => {
  it("fetches the note view at once in a sticky note", async () => {
    expect(await start("note-general-1")).toBe(1);
  });

  it("does not fetch it in the notes area", async () => {
    expect(await start("hub")).toBe(0);
  });
});
