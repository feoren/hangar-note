// @vitest-environment happy-dom
// A locked note on the desktop (ADR 0053): it starts covered, never shows a title but in its text,
// and is empty again before it answers a cover.
import { EditorView } from "@codemirror/view";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { createTranslator, I18nContext } from "./i18n";
import { LockedNoteWindow } from "./LockedNoteWindow";
import type { LockedNote, LockedStickyStatus } from "./lockedNotes";

const LABEL = "locked-note-3";
const COVERED: LockedStickyStatus = {
  phase: "locked",
  session: null,
  otherVault: false,
  charactersMissing: false,
};
const OPEN: LockedStickyStatus = { ...COVERED, phase: "unlocked", session: 7 };
const NOTE: LockedNote = {
  session: 7,
  opening: 1,
  id: "1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5",
  title: "Lantern plan",
  text: "Lantern plan\nsecret words",
  color: "mint",
  created: 1,
  updated: 2,
  version: "a".repeat(64),
  freshness: "current",
};

const api = vi.hoisted(() => {
  const order: string[] = [];
  const handlers = new Map<string, () => void>();
  const listener = (event: string) =>
    vi.fn((label: string, handler: () => void) => {
      handlers.set(`${event}:${label}`, handler);
      return Promise.resolve(() => undefined);
    });
  const says = (name: string) =>
    vi.fn(() => {
      order.push(name);
      return Promise.resolve(null);
    });
  return {
    order,
    handlers,
    onLockedCover: listener("cover"),
    onLockedChanged: listener("changed"),
    onCloseRequested: listener("close"),
    lockedStickyStatus: vi.fn(),
    lockedStickyUnlock: vi.fn(),
    lockedStickyOpen: vi.fn(),
    lockedSave: vi.fn(() => new Promise(() => undefined)),
    lockedDraft: vi.fn(() => Promise.resolve(null)),
    lockedStickyClose: says("close"),
    lockedDrawn: says("drawn"),
    lockedHandedOver: says("handed"),
    lockedSetNames: says("names"),
    lockedInput: says("input"),
    lockedLock: says("lock"),
    lockedCopy: says("copy"),
    windowReady: says("ready"),
    openHub: says("hub"),
  };
});

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  onCloseRequested: api.onCloseRequested,
  windowReady: api.windowReady,
  openHub: api.openHub,
}));
vi.mock("./lockedApi", () => api);

const t = createTranslator("en");
let host: HTMLDivElement;
let root: Root;

const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 0)));
const fire = (event: string) => {
  act(() => {
    api.handlers.get(`${event}:${LABEL}`)?.();
  });
};
const start = async (status: LockedStickyStatus) => {
  api.lockedStickyStatus.mockResolvedValue(status);
  act(() => {
    root.render(
      <I18nContext.Provider value={t}>
        <LockedNoteWindow
          label={LABEL}
          theme="light"
          look="hangar"
          font={undefined}
          size={undefined}
        />
      </I18nContext.Provider>,
    );
  });
  await settle();
};
const page = () => document.documentElement.outerHTML;
const holdsNothing = () => {
  expect(page()).not.toContain("Lantern plan");
  expect(page()).not.toContain("secret words");
};

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  api.order.length = 0;
  api.handlers.clear();
  api.lockedStickyOpen.mockReset().mockResolvedValue(NOTE);
  api.lockedStickyUnlock.mockReset().mockResolvedValue(OPEN);
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => {
    root.unmount();
  });
  host.remove();
  vi.unstubAllGlobals();
});

it("starts covered, says so and shows itself only then", async () => {
  await start(COVERED);
  expect(api.lockedStickyOpen).not.toHaveBeenCalled();
  expect(api.order.indexOf("drawn")).toBeGreaterThanOrEqual(0);
  expect(api.order.indexOf("drawn")).toBeLessThan(api.order.indexOf("ready"));
  expect(document.querySelector(".locked-cover-name")?.textContent).toBe(t("locked.sticky"));
  holdsNothing();
});

it("opens with its button", async () => {
  await start(COVERED);
  api.lockedStickyStatus.mockResolvedValue(OPEN);
  act(() => {
    document.querySelector<HTMLButtonElement>(".locked-cover .primary-button")?.click();
  });
  await settle();
  expect(document.querySelector(".cm-content")?.textContent).toContain("secret words");
  expect(document.title).not.toContain("Lantern");
});

it("rests with its lock in sight (ADR 0064)", async () => {
  await start(OPEN);
  const note = document.querySelector(".note");
  expect(note?.classList.contains("calm")).toBe(true);
  expect(document.querySelectorAll(".note-head .icon-button.stays")).toHaveLength(1);
  act(() => {
    document.documentElement.dispatchEvent(new MouseEvent("mouseenter"));
  });
  expect(note?.classList.contains("calm")).toBe(false);
});

it("says that text is not saved for as long as it is not, also under the pointer", async () => {
  await start(OPEN);
  const text = document.querySelector<HTMLElement>(".cm-content");
  const view = text && EditorView.findFromDOM(text);
  if (!view) throw new Error("no editor");
  vi.useFakeTimers();
  try {
    act(() => {
      view.dispatch({ changes: { from: 0, insert: "more " } });
    });
    act(() => {
      vi.advanceTimersByTime(3000);
    });
    const mark = () => document.querySelector(".note-head [role=status]")?.textContent;
    expect(mark()).toBe(t("notes.unsaved"));
    act(() => {
      document.documentElement.dispatchEvent(new MouseEvent("mouseenter"));
    });
    expect(mark()).toBe(t("notes.unsaved"));
  } finally {
    vi.useRealTimers();
  }
});

it("offers to leave the desktop when its note is gone", async () => {
  api.lockedStickyOpen.mockRejectedValue("not-found");
  await start(OPEN);
  expect(document.querySelector(".locked-cover button")?.textContent).toBe(t("locked.stickyLeave"));
  expect(document.querySelector('[role="alert"]')?.textContent).toBe(t("locked.errDamaged"));
});

it("is empty when it answers a cover, twice as well, and after a late answer", async () => {
  await start(OPEN);
  expect(page()).toContain("secret words");
  let answer: (note: LockedNote) => void = () => undefined;
  api.lockedStickyOpen.mockReturnValueOnce(
    new Promise<LockedNote>((resolve) => {
      answer = resolve;
    }),
  );
  fire("changed");
  await settle();
  api.lockedStickyStatus.mockResolvedValue(COVERED);
  api.order.length = 0;
  api.lockedDrawn.mockImplementationOnce(() => {
    holdsNothing();
    api.order.push("drawn");
    return Promise.resolve(null);
  });
  fire("cover");
  fire("cover");
  expect(api.order.filter((name) => name !== "names")).toEqual([
    "drawn",
    "handed",
    "drawn",
    "handed",
  ]);
  answer(NOTE);
  await settle();
  holdsNothing();
});

it("lets no text out by a selection that starts beside the note", async () => {
  await start(OPEN);
  const text = document.querySelector(".cm-content");
  if (text === null) throw new Error("no text");
  api.order.length = 0;
  window.getSelection()?.setBaseAndExtent(document.body, 0, text, text.childNodes.length);
  for (const type of ["copy", "dragstart"]) {
    const event = new Event(type, { bubbles: true, cancelable: true });
    act(() => {
      document.body.dispatchEvent(event);
    });
    expect(event.defaultPrevented, type).toBe(true);
  }
  expect(api.order).toEqual(["copy"]);
  window.getSelection()?.removeAllRanges();
});

it("searches in the open note, and its words leave the field only through the backend", async () => {
  await start(COVERED);
  expect(document.querySelector(`button[aria-label="${t("find.menu")}"]`)).toBeNull();
  api.lockedStickyStatus.mockResolvedValue(OPEN);
  act(() => {
    document.querySelector<HTMLButtonElement>(".locked-cover .primary-button")?.click();
  });
  await settle();
  act(() => {
    document.querySelector<HTMLButtonElement>(`button[aria-label="${t("find.menu")}"]`)?.click();
  });
  const field = document.querySelector<HTMLInputElement>(".cm-find input");
  if (field === null) throw new Error("no field");
  expect(document.activeElement).toBe(field);
  expect(field.getAttribute("autocomplete")).toBe("off");
  expect(field.getAttribute("spellcheck")).toBe("false");
  field.value = "secret words";
  act(() => {
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(document.querySelector(".cm-find-current")?.textContent).toBe("secret words");
  field.select();
  api.order.length = 0;
  const copy = new Event("copy", { bubbles: true, cancelable: true });
  act(() => {
    field.dispatchEvent(copy);
  });
  expect(copy.defaultPrevented).toBe(true);
  expect(api.order).toEqual(["copy"]);
  api.lockedStickyStatus.mockResolvedValue(COVERED);
  fire("cover");
  await settle();
  expect(document.querySelector(".cm-find")).toBeNull();
  holdsNothing();
});
