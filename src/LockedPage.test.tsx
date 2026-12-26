// @vitest-environment happy-dom
// The page of the locked notes (ADR 0053): nothing of them is left in it after a cover, and the
// steps of the set-up, the unlocking and the questions as somebody meets them.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { flushSync } from "react-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { ENDED_BEFORE } from "./compositionTesting";
import { createTranslator, I18nContext } from "./i18n";
import { LockedArea } from "./lockedArea";
import {
  closed,
  CODE,
  COPY_ID,
  fakeBackend,
  FORMER,
  HOME,
  later,
  news,
  none,
  note,
  NOTE_ID,
  opened,
  row,
  TEXT,
  TITLE,
  vault,
} from "./lockedFake.testing";
import type { LockedList, LockedStatus } from "./lockedNotes";
import { LockedPage } from "./LockedPage";
import { LockedSection } from "./LockedSection";
import type { Layout } from "./looks";
import { LockedEntry } from "./Sidebar";

vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  ...(await import("./dictationTestMic")).microphone,
}));

const t = createTranslator("en");
let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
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

const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 0)));

interface Place {
  layout?: Layout;
  narrow?: boolean;
}

async function page(status: LockedStatus, { layout = "hangar", narrow = false }: Place = {}) {
  const backend = fakeBackend();
  backend.now.status = status;
  const area = new LockedArea(backend, {
    commit: flushSync,
    forget: () => undefined,
    untitledTitles: ["Untitled"],
  });
  const m = {
    t,
    locked: area,
    look: layout === "paper" ? ("paper" as const) : ("hangar" as const),
    chooseLook: vi.fn(),
    quickKeys: "Ctrl+Shift+N",
    noticeSlot: <></>,
    progressText: ({ done, total }: { done: number; total: number }) =>
      t("notes.progress", { done, total }),
    language: "en" as const,
    now: 3,
    theme: "light" as const,
    noteTint: "calm" as const,
    newNoteColor: "mint" as const,
    colorNames: {},
    ownColors: [],
    folderOfScope: () => null,
    openPlace: vi.fn(),
    backToNotes: vi.fn(),
    setPageFind: vi.fn(),
    focusMode: false,
    setFocusMode: vi.fn(),
  };
  /** The page in this place; the window may change it later. */
  const draw = (place: Place) => {
    act(() => {
      root.render(
        <I18nContext.Provider value={t}>
          <LockedPage
            m={m}
            layout={place.layout ?? "hangar"}
            narrow={place.narrow ?? false}
            listResize={<div className="list-resize" />}
          />
        </I18nContext.Provider>,
      );
    });
  };
  draw({ layout, narrow });
  await act(async () => {
    await area.start();
    await area.show();
  });
  await settle();
  return { backend, area, m, draw };
}

const button = (text: string) => {
  const found = [...document.querySelectorAll("button")].find(
    (one) => one.textContent === text || one.getAttribute("aria-label") === text,
  );
  if (found === undefined) throw new Error(`no button ${text}`);
  return found;
};
const press = async (text: string) => {
  act(() => {
    button(text).click();
  });
  await settle();
};
const type = (input: HTMLInputElement, value: string) => {
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
};
/** Everything of the page, the values of its fields included. */
const everything = () =>
  document.documentElement.outerHTML +
  [...document.querySelectorAll("input, textarea")]
    .map((field) => (field instanceof HTMLInputElement ? field.value : ""))
    .join("\n");
const holdsNothing = () => {
  for (const secret of [TITLE, "secret words", CODE, "AAAA", "lantern"])
    expect(everything()).not.toContain(secret);
};

it("holds no title, no text and no search after a cover, nor after a late answer", async () => {
  const { backend, area } = await page(opened());
  await act(() => area.open(NOTE_ID));
  const search = document.querySelector<HTMLInputElement>(".locked-list input");
  if (search === null) throw new Error("no search");
  type(search, "lantern");
  expect(everything()).toContain("secret words");
  const read = later<ReturnType<typeof note>>();
  backend.lockedOpen.mockReturnValueOnce(read.promise);
  void area.open(NOTE_ID);
  await settle();

  backend.now.status = closed();
  backend.lockedDrawn.mockClear();
  // Synchronous: when the page answers the cover, it is empty already.
  backend.lockedDrawn.mockImplementationOnce(() => {
    holdsNothing();
    return Promise.resolve(null);
  });
  act(() => {
    area.cover();
  });
  expect(backend.lockedDrawn).toHaveBeenCalledTimes(1);
  read.resolve(note());
  await settle();
  holdsNothing();
  expect(document.querySelector(".cm-editor")).toBeNull();
  // The focus goes on where the notes open again.
  expect(document.activeElement?.textContent).toBe(t("locked.unlockHello"));
});

it("takes the new code and the typed groups away with a cover", async () => {
  const { area } = await page(none());
  await press(t("locked.setUp"));
  expect(everything()).toContain("AAAA");
  await press(t("sharedNotes.continue"));
  expect(everything()).not.toContain("BBBB");
  const groups = document.querySelectorAll<HTMLInputElement>(".locked-groups input");
  expect(groups).toHaveLength(2);
  for (const field of groups) type(field, "AAAA");
  act(() => {
    area.cover();
  });
  holdsNothing();
});

it("has the code alone chosen while Windows cannot confirm Hello", async () => {
  const { backend, area } = await page(opened());
  backend.lockedPrepareDevice.mockResolvedValue("unconfirmed");
  act(() => {
    area.offerHello();
  });
  await press(t("locked.helloUse"));
  expect(document.body.textContent).toContain(t("locked.helloUnconfirmed"));
  const only = button(t("locked.codeOnly"));
  expect(only.className).toContain("primary-button");
  expect(document.activeElement).toBe(only);
  expect(backend.lockedAddDevice).not.toHaveBeenCalled();
});

/** Selects from a line beside the page up to the end of `end`, and tells `type` there. */
const fromBeside = (end: Element, type: string) => {
  const beside = document.createElement("p");
  beside.textContent = "All notes";
  document.body.prepend(beside);
  window.getSelection()?.setBaseAndExtent(beside, 0, end, end.childNodes.length);
  const event = new Event(type, { bubbles: true, cancelable: true });
  act(() => {
    beside.dispatchEvent(event);
  });
  beside.remove();
  window.getSelection()?.removeAllRanges();
  return event.defaultPrevented;
};

it("lets no title or earlier version out by a selection that starts beside the page", async () => {
  const { backend, area } = await page(opened());
  const title = document.querySelector(".note-row-title");
  if (title === null) throw new Error("no title");
  expect(fromBeside(title, "copy")).toBe(true);
  expect(backend.lockedCopy).toHaveBeenCalledTimes(1);
  expect(backend.lockedCopy).toHaveBeenCalledWith(7, expect.stringContaining(TITLE));
  expect(fromBeside(title, "dragstart")).toBe(true);

  await act(() => area.open(NOTE_ID));
  await act(() => area.showVersions());
  await settle();
  const versions = document.querySelector(".versions-of");
  if (versions === null) throw new Error("no versions");
  backend.lockedCopy.mockClear();
  expect(fromBeside(versions, "copy")).toBe(true);
  expect(backend.lockedCopy).toHaveBeenCalledTimes(1);
  expect(fromBeside(versions, "dragstart")).toBe(true);
});

it("names the editor of a locked note a note, not a shared one", async () => {
  const { area } = await page(opened());
  await act(() => area.open(NOTE_ID));
  await settle();
  const label = document.querySelector(".cm-content")?.getAttribute("aria-label");
  expect(label).toBe(t("note.editorLabel"));
});

it("shows a plain success without a warning, on the page and in the sidebar", async () => {
  const left = { links: 0, images: 0, unclearTrash: 0, setAside: 0, versions: 0 };
  const show = async (versions: number) => {
    const ended = {
      journal: "journal",
      way: "lock" as const,
      scope: "general",
      note: "plain",
      locked: "locked",
      vault: HOME,
      outcome: { is: "done" as const, left: { ...left, versions } },
    };
    const status = opened({ news: news({ moves: { ...news().moves, ended: [ended] } }) });
    const { area } = await page(status);
    const label = document.querySelector(".locked-notices")?.getAttribute("aria-label");
    act(() => {
      root.render(
        <LockedEntry
          m={{ t, locked: area, place: "locked", openPlace: vi.fn() }}
          entryProps={{ "data-nav": "locked", tabIndex: 0, onFocus: vi.fn() }}
          onOpened={vi.fn()}
        />,
      );
    });
    expect(document.querySelector(".nav-item")).not.toBeNull();
    return { label, sign: document.querySelector(".nav-look") !== null };
  };
  expect(await show(0)).toEqual({ label: t("locked.title"), sign: false });
  expect(await show(1)).toEqual({ label: t("locked.look"), sign: true });
});

it("locks at once from the earlier versions too", async () => {
  const { backend, area } = await page(opened());
  await act(() => area.open(NOTE_ID));
  await act(() => area.showVersions());
  await press(t("locked.lockNow"));
  expect(backend.lockedLock).toHaveBeenCalledTimes(1);
});

it("removes Windows Hello only after a yes, with Cancel chosen", async () => {
  const { backend } = await page(opened());
  const ask = async () => {
    await press(t("notes.actionsFor", { title: t("locked.title") }));
    await press(t("locked.helloRemove"));
  };
  await ask();
  const text = document.querySelector("dialog")?.textContent ?? "";
  expect(text).toContain(t("locked.helloRemoveAsk"));
  expect(text).toContain(t("locked.helloRemoveText"));
  expect(document.activeElement?.textContent).toBe(t("sharedNotes.cancel"));
  await press(t("sharedNotes.cancel"));
  expect(document.querySelector("dialog")).toBeNull();
  expect(backend.lockedRemoveDevice).not.toHaveBeenCalled();
  await ask();
  await press(t("locked.helloRemoveYes"));
  expect(backend.lockedRemoveDevice.mock.calls).toEqual([[7]]);
});

it("looks again when Windows did not report locking yet", async () => {
  const { backend } = await page(closed({ watched: false }));
  expect(document.body.textContent).toContain(t("locked.errNotWatched"));
  backend.lockedStatus.mockClear();
  backend.now.status = closed();
  await press(t("locked.lookAgain"));
  expect(backend.lockedStatus).toHaveBeenCalledTimes(1);
  expect(document.body.textContent).not.toContain(t("locked.errNotWatched"));
});

it("cannot be written in while the note closes", async () => {
  const { backend, area } = await page(opened());
  await act(() => area.open(NOTE_ID));
  const closing = later<null>();
  backend.lockedClose.mockReturnValueOnce(closing.promise);
  act(() => void area.closeNote());
  expect(document.querySelector(".cm-content")?.getAttribute("aria-readonly")).toBe("true");
  closing.reject("not-saved");
  await settle();
  expect(document.querySelector(".cm-content")?.getAttribute("aria-readonly")).not.toBe("true");
});

it("starts over only after its question, and a missing folder comes before it", async () => {
  const { backend } = await page(
    closed({ home: { is: "trouble", code: "no-vault" }, vaults: [], notes: 0 }),
  );
  await press(t("locked.startOver"));
  expect(document.querySelector("dialog")?.textContent).toContain(t("locked.folderMissing"));
  expect(document.activeElement?.textContent).toBe(t("locked.lookAgain"));
  await press(t("locked.startOverAnyway"));
  const dialog = document.querySelector("dialog");
  expect(dialog?.textContent).toContain(t("locked.startOverNew"));
  expect(backend.lockedBeginSetUp).not.toHaveBeenCalled();
  act(() => {
    dialog?.querySelector<HTMLButtonElement>(".primary-button")?.click();
  });
  await settle();
  expect(backend.lockedBeginSetUp.mock.calls).toEqual([[true]]);
});

it("opens a place from another PC with its code first, and sets up anew only as a second step", async () => {
  const { backend } = await page(
    closed({
      home: { is: "none" },
      vaults: [vault({ vault: FORMER, trust: "unknown", notes: 0, device: false })],
      notes: 0,
    }),
  );
  expect(document.querySelector(".locked-card label")?.textContent).toBe(t("locked.openWithCode"));
  expect(document.activeElement).toBe(document.querySelector(".shared-code-input"));
  await press(t("locked.setUpNew"));
  expect(document.body.textContent).toContain(t("locked.startOverNew"));
  expect(backend.lockedBeginSetUp).not.toHaveBeenCalled();
  await press(t("locked.setUp"));
  expect(backend.lockedBeginSetUp.mock.calls).toEqual([[false]]);
});

it("offers nothing that writes in a former place, except to write there from now on", async () => {
  const { area } = await page(
    opened({
      open: FORMER,
      vaults: [vault(), vault({ vault: FORMER, trust: "read-only" })],
      news: news({ rescuedWaiting: true }),
    }),
  );
  await act(() => area.open(NOTE_ID));
  const labels = [...document.querySelectorAll("button")].map(
    (one) => one.getAttribute("aria-label") ?? one.textContent,
  );
  expect(labels).toContain(t("locked.allowWriting"));
  expect(labels).not.toContain(t("notes.new"));
  expect(document.querySelector(".cm-content")?.getAttribute("aria-readonly")).toBe("true");
  await press(t("notes.more"));
  const menu = document.querySelector(".popup-menu")?.textContent ?? "";
  expect(menu).not.toContain(t("locked.removeLock"));
  expect(menu).not.toContain(t("notes.rename"));
});

it("shows an unlock that failed next to the field and says it", async () => {
  const { backend } = await page(closed({ vaults: [vault({ device: false })] }));
  backend.lockedUnlockCode.mockRejectedValueOnce("wrong-code");
  const field = document.querySelector<HTMLInputElement>(".shared-code-input");
  if (field === null) throw new Error("no field");
  type(field, "AAAA");
  await press(t("sharedNotes.unlockButton"));
  expect(backend.lockedUnlockCode).toHaveBeenCalledWith(HOME, "AAAA");
  expect(document.querySelector('[role="alert"]')?.textContent).toBe(t("locked.errWrongCode"));
  expect(field.getAttribute("spellcheck")).toBe("false");
});

it("never names a note in the window's title, nor stores or logs anything of it", async () => {
  const logged = ["log", "info", "warn", "error"] as const;
  const spies = logged.map((level) => vi.spyOn(console, level));
  const { area } = await page(opened());
  await act(() => area.open(NOTE_ID));
  act(() => {
    area.change(`${TEXT}!`);
  });
  await settle();
  expect(document.title).not.toContain(TITLE);
  expect(JSON.stringify(Object.entries(localStorage))).not.toContain(TITLE);
  for (const spy of spies) {
    expect(JSON.stringify(spy.mock.calls)).not.toContain(TITLE);
    spy.mockRestore();
  }
});

it("says once that a text is not saved, and never asks to try again", async () => {
  const { backend, area } = await page(opened());
  await act(() => area.open(NOTE_ID));
  backend.lockedSave.mockRejectedValue("disk-full");
  act(() => {
    area.change(`${TEXT}!`);
  });
  await vi.waitFor(
    () => {
      expect(document.body.textContent).toContain(t("locked.saveFailed"));
    },
    { timeout: 3000 },
  );
  expect(document.body.textContent).not.toContain(t("error.failed"));
});

it("lets somebody choose 1, 5 or 15 minutes", () => {
  const onMinutes = vi.fn();
  act(() => {
    root.render(
      <I18nContext.Provider value={t}>
        <LockedSection minutes={5} language="en" onMinutes={onMinutes} />
      </I18nContext.Provider>,
    );
  });
  const choices = [...document.querySelectorAll<HTMLInputElement>("input[type=radio]")];
  expect(choices.map((one) => [one.value, one.checked])).toEqual([
    ["1", false],
    ["5", true],
    ["15", false],
  ]);
  act(() => {
    choices[2]?.click();
  });
  expect(onMinutes).toHaveBeenCalledWith(15);
});

/** Opens the one note and waits for its editor. */
async function openNote(place: Place, text = TEXT) {
  const all = await page(opened(), place);
  all.backend.lockedOpen.mockResolvedValue(note({ text }));
  await act(() => all.area.open(NOTE_ID));
  await settle();
  return all;
}
const one = (selector: string) => {
  const found = document.querySelector(selector);
  if (found === null) throw new Error(`no ${selector}`);
  return found;
};
const names = () =>
  [...document.querySelectorAll("button, input")].map(
    (each) => each.getAttribute("aria-label") ?? each.textContent,
  );

it("stands in the same columns as the other notes, without a page of its own around them", async () => {
  await openNote({}, `${TEXT}\n- [x] one\n- [ ] two`);
  const area = one(".notes-area.layout-hangar");
  expect([...area.children].map((child) => child.className)).toEqual([
    "list-pane locked-list",
    "list-resize",
    "note-pane locked-note hangar-editor",
  ]);
  expect(document.querySelector(".shared-page")).toBeNull();
  expect(names()).not.toContain(t("notes.backToNotes"));
  // The chosen row and the note in the note's color, its name and tools in the head.
  expect(one(".note-item.active").getAttribute("style")).toContain("--row-bg");
  // Calm (ADR 0057): the head in the note's color, the pane with its edge alone.
  expect(one(".hangar-head").getAttribute("style")).toContain("--note-bg");
  expect(one(".hangar-editor").getAttribute("style")).not.toContain("--note-bg");
  expect(one(".hangar-editor").getAttribute("style")).toContain("--note-edge");
  expect(one(".hangar-head .hangar-title").textContent).toBe(TITLE);
  expect(one(".hangar-head .hangar-progress").textContent).toContain("1/2");
  expect(names()).toEqual(expect.arrayContaining([t("notes.color"), t("notes.toDesktop")]));
  expect(document.querySelector(".hangar-head .look-switch")).not.toBeNull();
  expect(one(".cursor-footer").textContent).toContain("Ln ");
  // Line numbers only once they are switched on, in the same editor.
  expect(document.querySelector(".cm-lineNumbers")).toBeNull();
  const content = one(".cm-content");
  await act(async () => {
    const numbers = one('.cursor-footer [role="switch"]');
    if (numbers instanceof HTMLElement) numbers.click();
    await Promise.resolve();
  });
  expect(document.querySelector(".cm-lineNumbers")).not.toBeNull();
  expect(one(".cm-content")).toBe(content);
});

it("marks a locked note with a lock that a screen reader hears, in the list and in the head", async () => {
  await openNote({});
  for (const place of [".note-row", ".hangar-head"]) {
    expect(one(`${place} .sr-only`).textContent).toBe(t("locked.sticky"));
    expect(document.querySelector(`${place} svg`)).not.toBeNull();
  }
  expect(one(".locked-strip h1").textContent).toBe(t("locked.title"));
});

const PLACES = [
  { layout: "hangar", narrow: false },
  { layout: "hangarNarrow", narrow: false },
  { layout: "hangarNarrow", narrow: true },
  { layout: "paper", narrow: false },
] as const;
it.each(PLACES)("keeps nothing after a cover and locks at a click: %o", async (place) => {
  const { backend, area } = await openNote(place);
  await press(t("notes.color"));
  expect(document.querySelector(".popup-menu .menu-swatch")).not.toBeNull();
  // Where the list is hidden or waits behind the sheet, the note has the button itself.
  const alone = place.narrow || place.layout === "paper";
  const here = one(alone ? ".locked-note .locked-now" : ".locked-strip .locked-now");
  expect(document.querySelectorAll(".locked-note .locked-now")).toHaveLength(alone ? 1 : 0);
  act(() => {
    if (here instanceof HTMLElement) here.click();
  });
  await settle();
  expect(backend.lockedLock).toHaveBeenCalledTimes(1);
  backend.now.status = closed();
  backend.lockedDrawn.mockImplementationOnce(() => {
    holdsNothing();
    for (const gone of [".cursor-footer", ".popup-menu", ".color-dot", "[style*='--note-']"])
      expect(document.querySelector(gone)).toBeNull();
    return Promise.resolve(null);
  });
  backend.lockedDrawn.mockClear();
  act(() => {
    area.cover();
  });
  expect(backend.lockedDrawn).toHaveBeenCalledTimes(1);
});

it("lies as cards on paper's table and opens as a sheet over them", async () => {
  const { backend, area } = await openNote({ layout: "paper" });
  expect(one(".layout-paper .locked-cards .card .card-meta .sr-only").textContent).toBe(
    t("locked.sticky"),
  );
  expect(one(".paper-room").hasAttribute("inert")).toBe(true);
  const sheet = one(".paper-sheet");
  expect([sheet.getAttribute("role"), sheet.getAttribute("aria-modal")]).toEqual([
    "dialog",
    "true",
  ]);
  expect(one(".sheet-head").textContent).toContain(t("locked.sticky"));
  const escape = (init: KeyboardEventInit = {}) => {
    act(() => {
      one(".cm-content").dispatchEvent(
        new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true, ...init }),
      );
    });
    return settle();
  };
  // An Escape that ends a composition closes nothing.
  await escape({ isComposing: true });
  await escape(ENDED_BEFORE);
  expect(backend.lockedClose).not.toHaveBeenCalled();
  await escape();
  expect(backend.lockedClose).toHaveBeenCalledTimes(1);
  expect(area.get().opened).toBeNull();
  expect(document.querySelector(".paper-sheet")).toBeNull();
  expect(one(".paper-room").hasAttribute("inert")).toBe(false);
  expect(document.activeElement).toBe(one(".card-open"));
});

it("shows the list or the note where the room is narrow, with the way back", async () => {
  const { area } = await openNote({ layout: "hangarNarrow", narrow: true });
  expect(one(".layout-hangar-narrow").getAttribute("data-pane")).toBe("note");
  expect(one(".note-crumb").textContent).toBe(t("locked.sticky"));
  await press(t("notes.backToList"));
  expect(area.get().opened).toBeNull();
  expect(one(".layout-hangar-narrow").getAttribute("data-pane")).toBe("list");
  expect(document.querySelectorAll(".look-switch")).toHaveLength(1);
});

it("leaves out what a locked note cannot do", async () => {
  await openNote({});
  await press(t("notes.more"));
  const said = [...names(), one(".popup-menu").textContent].join("\n");
  for (const key of [
    "notes.preview",
    "tray.today",
    "templates.newFrom",
    "categories.heading",
    "pin.pin",
    "archive.move",
    "notes.copyMarkdown",
  ] as const)
    expect(said).not.toContain(t(key));
  expect(document.querySelector(".note-chat-tone, .note-row-excerpt, .note-backlinks")).toBeNull();
  expect(one(".cm-content").getAttribute("spellcheck")).toBe("false");
});

const rowsOf = (...rows: LockedList["rows"]): LockedList => ({
  rows,
  damaged: 0,
  newer: 0,
  foreign: 0,
  misplaced: [],
});
const key = (target: Element, name: string, shiftKey = false) => {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, shiftKey, bubbles: true, cancelable: true }),
    );
  });
  return settle();
};
const field = () => {
  const found = one(".hangar-rename, .note-rename");
  if (!(found instanceof HTMLInputElement)) throw new Error("no field for the title");
  return found;
};

it("shows the first note at once, before the list knows it", async () => {
  const { backend, area } = await page(opened({ vaults: [vault({ notes: 0 })] }), {
    layout: "hangarNarrow",
  });
  backend.lockedList.mockResolvedValue(rowsOf());
  await act(() => area.refresh());
  await settle();
  expect(document.querySelector(".is-empty")).not.toBeNull();
  const list = later<LockedList>();
  backend.lockedList.mockReturnValue(list.promise);
  backend.lockedOpen.mockResolvedValue(note({ id: COPY_ID, title: "Untitled", text: "" }));
  await press(t("notes.new"));
  expect(document.querySelector(".is-empty")).toBeNull();
  expect(document.activeElement).toBe(one(".cm-content"));
  list.resolve(rowsOf(row({ id: COPY_ID, title: "Untitled" })));
  await settle();
  expect(document.activeElement).toBe(one(".cm-content"));
});

it("takes the focus into the trash and back to the notes", async () => {
  await page(opened());
  await press(t("notes.actionsFor", { title: t("locked.title") }));
  await press(t("notes.trash"));
  expect(document.activeElement).toBe(one("[data-locked-back]"));
  await key(one("[data-locked-back]"), "Escape");
  expect(document.activeElement).toBe(one("[data-locked-focus]"));
});

it.each(PLACES)("names no note in a tooltip: %o", async (place) => {
  // A first line of its own, so that every look shows the title above the text.
  const { area } = await openNote(place, "another first line");
  const told = () =>
    [...document.querySelectorAll("[title]")].map((each) => each.getAttribute("title"));
  expect(everything()).toContain(TITLE);
  expect(told().filter((each) => each?.includes(TITLE))).toEqual([]);
  await act(() => area.closeNote());
  expect(told().filter((each) => each?.includes(TITLE))).toEqual([]);
});

it("renames with F2 and Enter, leaves it with Escape, and takes what was typed on leaving", async () => {
  const { backend } = await openNote({});
  await key(one(".cm-content"), "F2");
  expect(document.activeElement).toBe(field());
  expect(field().value).toBe(TITLE);
  type(field(), "Dropped");
  await key(field(), "Escape");
  expect(backend.lockedRename).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(one(".cm-content"));

  await key(one(".cm-content"), "F2");
  expect(field().value).toBe(TITLE);
  type(field(), "  By Enter ");
  await key(field(), "Enter");
  expect(backend.lockedRename.mock.calls).toEqual([[7, NOTE_ID, "By Enter"]]);
  expect(document.activeElement).toBe(one(".cm-content"));

  await key(one(".cm-content"), "F2");
  type(field(), "By leaving");
  act(() => {
    field().blur();
  });
  await settle();
  expect(backend.lockedRename.mock.calls[1]).toEqual([7, NOTE_ID, "By leaving"]);
  expect(document.querySelector(".hangar-rename")).toBeNull();
});

it("keeps a half typed title when the window's width changes the columns", async () => {
  const { backend, area, draw } = await openNote({});
  await key(one(".cm-content"), "F2");
  type(field(), "Half ty");
  draw({ layout: "hangarNarrow" });
  await settle();
  expect(document.activeElement).toBe(one(".note-rename"));
  expect(field().value).toBe("Half ty");
  draw({ layout: "hangar" });
  await settle();
  expect(field().value).toBe("Half ty");
  expect(backend.lockedRename).not.toHaveBeenCalled();
  act(() => {
    area.cover();
  });
  expect(everything()).not.toContain("Half ty");
});

it("lets nothing learn, check or complete what is searched for or a title", async () => {
  await openNote({});
  await key(one(".cm-content"), "F2");
  for (const each of [one(".locked-list input"), field()]) {
    const guarded = ["spellcheck", "autocomplete", "autocorrect", "autocapitalize"];
    expect(
      [...guarded, "writingsuggestions", "translate"].map((name) => each.getAttribute(name)),
    ).toEqual(["false", "off", "off", "off", "false", "no"]);
  }
});

it("says that a place to read only has no notes", async () => {
  const { backend, area } = await page(
    opened({ open: FORMER, vaults: [vault({ vault: FORMER, trust: "read-only", notes: 0 })] }),
  );
  expect(document.body.textContent).not.toContain(t("search.empty"));
  backend.lockedList.mockResolvedValue(rowsOf());
  await act(() => area.refresh());
  await settle();
  expect(one(".locked-list").textContent).toContain(t("search.empty"));
});

it("goes on at a note that stays when an empty new one closes", async () => {
  const { backend, area } = await page(opened());
  const both = rowsOf(row({ id: COPY_ID, title: "Untitled" }), row());
  backend.lockedList.mockResolvedValue(both);
  backend.lockedOpen.mockResolvedValue(note({ id: COPY_ID, title: "Untitled", text: "" }));
  await press(t("notes.new"));
  expect(document.querySelectorAll(".note-row")).toHaveLength(2);
  const thrown = later<boolean>();
  backend.lockedDiscardBlank.mockReturnValueOnce(thrown.promise);
  act(() => void area.closeNote());
  await settle();
  const focused = document.activeElement;
  expect(focused?.textContent).toContain(TITLE);
  backend.lockedList.mockResolvedValue(rowsOf(row()));
  thrown.resolve(true);
  await settle();
  expect(document.activeElement).toBe(focused);
  expect(document.querySelectorAll(".note-row")).toHaveLength(1);
});

it("keeps Tab inside paper's sheet at both ends", async () => {
  await openNote({ layout: "paper" });
  const sheet = one(".paper-sheet");
  const first = sheet.querySelector<HTMLElement>("button:not([tabindex='-1'])");
  if (first === null) throw new Error("no button");
  // The status line's switch for the line numbers comes last.
  const last = sheet.querySelector<HTMLElement>('.cursor-footer [role="switch"]');
  if (last === null) throw new Error("no switch");
  act(() => {
    last.focus();
  });
  await key(last, "Tab");
  expect(document.activeElement).toBe(first);
  await key(first, "Tab", true);
  expect(document.activeElement).toBe(last);
});
