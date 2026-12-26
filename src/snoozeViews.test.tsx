// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ listNotes: vi.fn() }));
vi.mock("./api", async (actual) => ({ ...(await actual<typeof import("./api")>()), ...api }));

import { mount, press, type, unmount } from "./domTest";
import { LaterPage } from "./LaterPage";
import { SnoozeDialog } from "./SnoozeDialog";

const row = (id: string, until: string | null) => ({
  folderKey: "general",
  path: null,
  id,
  title: `Note ${id}`,
  color: "amber",
  snooze: until === null ? null : { until },
});

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 26, 12) });
});

afterEach(() => {
  unmount();
  vi.useRealTimers();
  vi.resetAllMocks();
});

describe("the page of the notes put away", () => {
  it("lists only those, the soonest first, and brings one back", async () => {
    api.listNotes.mockResolvedValue([
      row("1", "2027-02-01"),
      row("2", null),
      { ...row("3", "2027-01-01"), symbol: "star" },
      row("4", "2026-12-26"),
    ]);
    const onBringBack = vi.fn();
    const host = await mount(
      <LaterPage
        folders={[{ path: null }]}
        mixed={false}
        language="en"
        theme="dark"
        writable
        refresh={0}
        projectLabel={() => ""}
        onOpen={vi.fn()}
        onBringBack={onBringBack}
        onChangeDay={vi.fn()}
        onBack={vi.fn()}
      />,
    );
    const titles = [...host.querySelectorAll(".note-row-title")].map((each) => each.textContent);
    expect(titles).toEqual(["Note 3", "Note 1"]);
    // The sign before the title (ADR 0079), as in the list and the archive.
    const signs = [...host.querySelectorAll(".note-row-title")].map(
      (each) => each.querySelector(".note-symbol")?.getAttribute("aria-label") ?? null,
    );
    expect(signs).toEqual(["Star", null]);
    await press("Bring back now: Note 3");
    expect(onBringBack).toHaveBeenCalledWith({ folder: { path: null }, id: "3" }, "Note 3");
  });
});

describe("the dialog", () => {
  const dialog = (snooze: { until: string } | null, onChoose: (day: string | null) => void) =>
    mount(
      <SnoozeDialog
        title="Plan"
        snooze={snooze}
        language="en"
        today="2026-12-26"
        onChoose={onChoose}
        onClose={vi.fn()}
      />,
    );

  it("puts the note away with one click", async () => {
    const onChoose = vi.fn();
    const host = await dialog(null, onChoose);
    const first = host.querySelector<HTMLButtonElement>(".snooze-choice");
    if (first === null) throw new Error("no choice");
    expect(document.activeElement).toBe(first);
    await press(first);
    expect(onChoose).toHaveBeenCalledWith("2026-12-27");
    expect(host.textContent).not.toContain("Bring back now");
  });

  it("takes only a later day and brings an away note back", async () => {
    const onChoose = vi.fn();
    const host = await dialog({ until: "2027-01-05" }, onChoose);
    const field = host.querySelector("input");
    const apply = host.querySelector<HTMLButtonElement>('button[type="submit"]');
    if (field === null || apply === null) throw new Error("no date field");
    type(field, "2026-12-26");
    expect(apply.disabled).toBe(true);
    type(field, "2027-03-01");
    await press(apply);
    expect(onChoose).toHaveBeenLastCalledWith("2027-03-01");
    await press("Bring back now");
    expect(onChoose).toHaveBeenLastCalledWith(null);
  });
});
