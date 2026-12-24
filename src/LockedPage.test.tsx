// @vitest-environment happy-dom
// The page of the locked notes (ADR 0053): nothing of them is left in it after a cover, and the
// steps of the set-up, the unlocking and the questions as somebody meets them.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { flushSync } from "react-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { createTranslator, I18nContext } from "./i18n";
import { LockedArea } from "./lockedArea";
import {
  closed,
  CODE,
  fakeBackend,
  FORMER,
  HOME,
  later,
  news,
  none,
  note,
  NOTE_ID,
  opened,
  TEXT,
  TITLE,
  vault,
} from "./lockedFake.testing";
import type { LockedStatus } from "./lockedNotes";
import { LockedPage } from "./LockedPage";
import { LockedSection } from "./LockedSection";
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

async function page(status: LockedStatus) {
  const backend = fakeBackend();
  backend.now.status = status;
  const area = new LockedArea(backend, {
    commit: flushSync,
    forget: () => undefined,
    untitledTitles: ["Untitled"],
  });
  const m = {
    locked: area,
    language: "en" as const,
    now: 3,
    theme: "light" as const,
    newNoteColor: "mint" as const,
    colorNames: {},
    ownColors: [],
    folderOfScope: () => null,
    openPlace: vi.fn(),
    backToNotes: vi.fn(),
  };
  act(() => {
    root.render(
      <I18nContext.Provider value={t}>
        <LockedPage m={m} />
      </I18nContext.Provider>,
    );
  });
  await act(async () => {
    await area.start();
    await area.show();
  });
  await settle();
  return { backend, area, m };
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
