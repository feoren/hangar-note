// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  cleanupScan: vi.fn(),
  cleanupCancel: vi.fn(),
  cleanupDelete: vi.fn(),
  changeNotes: vi.fn(),
  setNoteSnooze: vi.fn(),
}));
vi.mock("./api", async (actual) => ({ ...(await actual<typeof import("./api")>()), ...api }));

import { CleanupPage } from "./CleanupPage";
import { findButton, mount, press, settle, unmount, update } from "./domTest";

const note = (id: string, over = {}) => ({
  folderKey: "general",
  path: null,
  id,
  title: `Note ${id}`,
  updatedAt: 0,
  opened: null,
  version: `v${id}`,
  color: "amber",
  preview: "text",
  pinned: false,
  onDesktop: false,
  inbox: false,
  snooze: null,
  tasks: false,
  reminder: false,
  files: false,
  linked: false,
  ...over,
});

const SCAN = {
  empty: [note("1"), note("2", { onDesktop: true })],
  duplicates: [],
  old: [note("3", { pinned: true })],
  cut: false,
  cancelled: false,
};

const release = vi.fn();

const view = (refresh = 0) => (
  <CleanupPage
    folders={[{ path: null }]}
    language="en"
    theme="dark"
    writable
    projectLabel={() => ""}
    onOpen={vi.fn()}
    release={release}
    onChanged={vi.fn()}
    onBack={onBack}
    refresh={refresh}
  />
);

const onBack = vi.fn();
const page = () => mount(view());

function box(title: string): HTMLInputElement {
  const found = document.querySelector<HTMLInputElement>(`input[aria-label="Select ${title}"]`);
  if (found === null) throw new Error(`no box ${title}`);
  return found;
}

beforeEach(() => {
  api.cleanupScan.mockResolvedValue(SCAN);
  api.cleanupCancel.mockResolvedValue(null);
  api.cleanupDelete.mockResolvedValue([null]);
  api.changeNotes.mockResolvedValue([null]);
  release.mockResolvedValue(true);
});

afterEach(() => {
  unmount();
  vi.resetAllMocks();
});

describe("the clean-up page", () => {
  it("chooses nothing by itself and never a note on the desktop", async () => {
    await page();
    expect(findButton("Move to trash")).toBeNull();
    expect(box("Note 1").checked).toBe(false);
    expect(box("Note 2").disabled).toBe(true);
  });

  it("moves only the chosen notes into the trash, with their versions, and takes it back", async () => {
    await page();
    await press(box("Note 3"));
    await press("Move to trash");
    expect(api.cleanupDelete).toHaveBeenCalledWith([
      { folder: { path: null }, id: "3", version: "v3" },
    ]);
    await press("Undo");
    expect(api.changeNotes).toHaveBeenCalledWith([{ folder: { path: null }, id: "3" }], {
      kind: "restore",
    });
  });

  it("counts a note the backend left where it is", async () => {
    api.cleanupDelete.mockResolvedValue(["changed"]);
    await page();
    await press(box("Note 1"));
    await press("Move to trash");
    expect(document.body.textContent).toContain("1 note stayed");
    expect(findButton("Undo")).toBeNull();
  });

  it("changes nothing when the open note cannot be saved", async () => {
    release.mockResolvedValue(false);
    await page();
    await press(box("Note 1"));
    await press("Move to trash");
    expect(release).toHaveBeenCalled();
    expect(api.cleanupDelete).not.toHaveBeenCalled();
  });

  it("can be stopped while it looks", async () => {
    api.cleanupScan.mockReturnValue(new Promise(() => undefined));
    await page();
    await press("Stop");
    expect(api.cleanupCancel).toHaveBeenCalled();
    expect(findButton("Look again")).not.toBeNull();
  });

  const many = (count: number) => ({
    ...SCAN,
    empty: Array.from({ length: count }, (_, at) => note(`m${String(at)}`)),
    old: [],
  });

  const chooseAll = async (count: number) => {
    for (let at = 0; at < count; at++) await press(box(`Note m${String(at)}`));
  };

  it("gives an archived note its day back with Undo", async () => {
    const snooze = { until: "2000-01-01" };
    api.cleanupScan.mockResolvedValue({ ...SCAN, old: [note("3", { snooze })] });
    await page();
    await press(box("Note 3"));
    await press("Move to archive");
    await press("Undo");
    expect(api.setNoteSnooze).toHaveBeenCalledWith({ path: null }, "3", snooze);
  });

  it("gives the other notes their day back when one cannot get it", async () => {
    const snooze = { until: "2000-01-01" };
    api.cleanupScan.mockResolvedValue({
      ...SCAN,
      empty: [],
      old: [note("3", { snooze }), note("4", { snooze })],
    });
    api.changeNotes.mockResolvedValue([null, null]);
    api.setNoteSnooze.mockRejectedValueOnce("read-only");
    await page();
    await press(box("Note 3"));
    await press(box("Note 4"));
    await press("Move to archive");
    await press("Undo");
    expect(api.setNoteSnooze).toHaveBeenCalledWith({ path: null }, "4", snooze);
  });

  it("puts the focus on Undo after a move, else on Back", async () => {
    await page();
    await press(box("Note 1"));
    await press("Move to trash");
    expect(document.activeElement).toBe(findButton("Undo"));
    await press("Undo");
    expect(document.activeElement).toBe(findButton("Back"));
  });

  it("offers Undo for what was done when a later packet fails", async () => {
    api.cleanupScan.mockResolvedValue(many(101));
    api.cleanupDelete
      .mockResolvedValueOnce(Array.from({ length: 100 }, () => null))
      .mockRejectedValueOnce("read-only");
    await page();
    await press("Show 1 more");
    await chooseAll(101);
    await press("Move to trash");
    expect(findButton("Undo")).not.toBeNull();
  });

  it("takes back every packet before it reports a failure", async () => {
    api.cleanupScan.mockResolvedValue(many(101));
    api.cleanupDelete
      .mockResolvedValueOnce(Array.from({ length: 100 }, () => null))
      .mockResolvedValueOnce([null]);
    api.changeNotes
      .mockResolvedValueOnce(Array.from({ length: 100 }, () => "not-found"))
      .mockResolvedValueOnce([null]);
    await page();
    await press("Show 1 more");
    await chooseAll(101);
    await press("Move to trash");
    await press("Undo");
    expect(api.changeNotes).toHaveBeenCalledTimes(2);
  });

  it("leaves Escape to an open dialog", async () => {
    await page();
    const dialog = document.body.appendChild(document.createElement("dialog"));
    dialog.setAttribute("open", "");
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
    expect(onBack).not.toHaveBeenCalled();
    dialog.remove();
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", cancelable: true }));
    expect(onBack).toHaveBeenCalled();
  });

  it("chooses a row by its title", async () => {
    await page();
    const title = document.querySelector<HTMLElement>(".cleanup-title");
    if (title === null) throw new Error("no title");
    await press(title);
    expect(box("Note 1").checked).toBe(true);
  });

  it("looks again when the notes changed, so a note locked elsewhere goes", async () => {
    await page();
    api.cleanupScan.mockResolvedValue({ ...SCAN, empty: [] });
    update(view(1));
    await settle();
    expect(document.body.textContent).not.toContain("Note 1");
  });
});
