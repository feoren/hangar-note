// @vitest-environment happy-dom
// The notes side by side (ADR 0071) from the window's side: the whole notes area with the real
// editor, over a small backend that keeps the notes as the real one does, with a version per file.

import { EditorView } from "@codemirror/view";
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AppSettings } from "./appSettings";
import { createTranslator, I18nContext } from "./i18n";
import type { Look } from "./looks";
import { PANES_KEY, readPanes } from "./panesStore";
import { dice } from "./testDice";

interface File {
  title: string;
  text: string;
  version: number;
  onDesktop?: boolean;
  archived?: boolean;
  snooze?: { until: string } | null;
  symbol?: string | undefined;
}

interface Disk {
  files: Map<string, File>;
  broken: boolean;
  slow: (command: string) => number;
  flushed: boolean[];
  deleted: string[];
  /** The text a note went into the trash with. */
  trashed: string[];
  /** How often a note was to be made. */
  creates: number;
  /** The texts that went to the clipboard. */
  copied: string[];
  /** The text snippets (ADR 0072). */
  snippets: { id: string; key: string; text: string }[];
  /** The suggestion of links (ADR 0076) and the titles never offered. */
  linkHints: boolean;
  ignored: string[];
  /** What takes the splits and merges back (ADR 0075), by their number. */
  undos: (() => void)[];
  /** The code merging is refused with, `null` while it works. */
  mergeRefused: string | null;
  handlers: Map<string, Set<() => void>>;
}

const disk = vi.hoisted((): Disk => ({
  files: new Map(),
  /** Every write fails, as with a full disk. */
  broken: false,
  /** How long an answer to a command takes, in ms. */
  slow: () => 0,
  flushed: [],
  deleted: [],
  trashed: [],
  creates: 0,
  copied: [],
  snippets: [],
  linkHints: false,
  ignored: [],
  undos: [],
  mergeRefused: null,
  handlers: new Map(),
}));

/** Keeps the notes of `ids` as they are; the answer takes back what is done to them after it. */
function takeBack(ids: readonly string[]): (made: string) => number {
  const before = ids.map((id) => ({ id, file: { ...disk.files.get(id) } }));
  return (made) => {
    const after = [...ids, made].map((id) => ({ id, version: disk.files.get(id)?.version }));
    disk.undos.push(() => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
      if (after.some((each) => disk.files.get(each.id)?.version !== each.version)) throw "changed";
      disk.files.delete(made);
      for (const { id, file } of before) {
        const { title = "", text = "", version = 0 } = file;
        disk.files.set(id, { title, text, version: version + 2 });
      }
    });
    return disk.undos.length - 1;
  };
}

function fire(event: string): void {
  for (const handler of [...(disk.handlers.get(event) ?? [])]) handler();
}

function row(id: string, file: File) {
  return {
    folderKey: "general",
    path: null,
    id,
    title: file.title,
    updatedAt: 1,
    order: 0,
    color: "lemon",
    onDesktop: file.onDesktop === true,
    archived: file.archived === true,
    snooze: file.snooze ?? null,
    ...(file.symbol === undefined ? {} : { symbol: file.symbol }),
    preview: file.text,
  };
}

const has = <K extends string>(value: unknown, name: K): value is Record<K, unknown> =>
  typeof value === "object" && value !== null && name in value;
const isSnooze = (value: unknown): value is { until: string } => has(value, "until");
/** The notes of a call that takes several, each at the version the page read. */
const sent = (value: unknown): { id: string; version: string }[] =>
  Array.isArray(value)
    ? value.flatMap((each: unknown) =>
        has(each, "id") && has(each, "version")
          ? [{ id: String(each.id), version: String(each.version) }]
          : [],
      )
    : [];

const ATTACHED = `files/${"a".repeat(32)}/Plan.pdf`;

const ANSWERS: Record<string, unknown> = {
  get_status: { access: { state: "writable" }, rootKind: "development", project: null },
  take_hub_requests: [],
  list_note_folders: [],
  list_archive: [],
  list_trash: [],
  note_titles: [],
  note_backlinks: [],
  list_categories: [],
  list_saved_searches: [],
  search_notes: [],
  list_templates: [],
  list_desk_sets: [],
  open_tasks: { notes: [], cut: false },
  notes_with_open_tasks: { notes: [], cut: false },
  drive_sync_status: { phase: "absent", synced: {} },
  hangar_installed: false,
};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (command: string, args: Record<string, unknown> = {}): Promise<unknown> => {
    const wait = disk.slow(command);
    const { files } = disk;
    if (wait > 0) await new Promise((resolve) => setTimeout(resolve, wait));
    // Asked by a test that is over: its answer must not reach the files of the next one.
    if (disk.files !== files) return new Promise(() => undefined);
    const id = typeof args["id"] === "string" ? args["id"] : "";
    const file = disk.files.get(id);
    switch (command) {
      case "list_notes":
        return [...disk.files]
          .filter(([, its]) => its.archived !== true)
          .map(([each, its]) => row(each, its));
      case "read_note":
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (file === undefined) throw "not-found";
        return {
          ...row(id, file),
          text: file.text,
          version: String(file.version),
          onTop: false,
          autoTitled: false,
        };
      case "write_note":
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (disk.broken || file === undefined) throw "disk full";
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (file.onDesktop === true) throw "on-desktop";
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (args["expected"] !== String(file.version)) throw "changed";
        file.text = String(args["text"]);
        file.version += 1;
        return String(file.version);
      case "create_note": {
        disk.creates += 1;
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (disk.broken) throw "disk full";
        const made = `neu${String(disk.files.size)}`;
        const fresh = { title: "Notiz", text: "", version: 1 };
        disk.files.set(made, fresh);
        return { ...row(made, fresh), text: "", version: "1", onTop: false, autoTitled: true };
      }
      case "rename_note":
        if (file !== undefined) file.title = String(args["title"]);
        return null;
      case "copy_text":
        disk.copied.push(String(args["text"]));
        return null;
      case "to_desktop":
        if (file !== undefined) file.onDesktop = true;
        return null;
      case "from_desktop":
        if (file !== undefined) file.onDesktop = false;
        return null;
      case "delete_note":
        disk.trashed.push(file?.text ?? "");
        disk.files.delete(id);
        disk.deleted.push(id);
        return true;
      case "add_note_file":
        return { address: ATTACHED, name: "Plan.pdf" };
      case "read_note_file":
        return { name: "Plan.pdf", size: 2048, action: "open" };
      case "note_titles":
        return disk.linkHints
          ? [...disk.files].map(([each, its]) => ({ ...row(each, its), updatedAt: 1 }))
          : [];
      case "ignore_link_title":
        disk.ignored = [...disk.ignored, String(args["title"])];
        return null;
      case "split_note": {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (file === undefined || args["expected"] !== String(file.version)) throw "changed";
        const parts = [args["before"], args["moved"], args["after"]].map(String);
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (parts.join("") !== file.text) throw "changed";
        const undo = takeBack([id]);
        const title = "Teil";
        disk.files.set(title, { title, text: String(args["moved"]), version: 1 });
        file.text = `${String(args["before"])}[[${title}]]${String(args["after"])}`;
        file.version += 1;
        return { id: title, title, undo: undo(title) };
      }
      case "merge_notes": {
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- as the backend answers
        if (disk.mergeRefused !== null) throw disk.mergeRefused;
        const sources = Array.isArray(args["sources"])
          ? args["sources"].map((each: unknown) => (has(each, "id") ? String(each.id) : ""))
          : [];
        const undo = takeBack(sources);
        const text = sources.map((each) => disk.files.get(each)?.text ?? "").join("");
        for (const each of sources) disk.files.delete(each);
        const title = "Alles";
        disk.files.set(title, { title, text, version: 1 });
        const counts = { trashed: sources.length, kept: 0, skipped: 0 };
        return { path: null, id: title, title, ...counts, undo: undo(title) };
      }
      case "undo_restructure":
        disk.undos[Number(args["undo"])]?.();
        return 0;
      case "list_snippets":
        return { snippets: disk.snippets, newer: false };
      case "set_note_archived":
        if (file !== undefined) {
          file.archived = args["archived"] === true;
          // The archive ends the day a note was put away until, as the backend has it.
          file.snooze = null;
        }
        return args["archived"];
      case "set_note_symbol": {
        const { symbol } = args;
        if (file !== undefined) file.symbol = typeof symbol === "string" ? symbol : undefined;
        return symbol;
      }
      case "set_note_snooze": {
        const before = file?.snooze ?? null;
        if (file !== undefined) file.snooze = isSnooze(args["snooze"]) ? args["snooze"] : null;
        return before;
      }
      case "cleanup_scan": {
        const old = [...disk.files].map(([each, its]) => ({
          ...row(each, its),
          version: String(its.version),
          opened: null,
          pinned: false,
          protected: false,
        }));
        return { empty: [], duplicates: [], old, cut: false, cancelled: false };
      }
      case "cleanup_delete":
        return sent(args["notes"]).map((each) => {
          const its = disk.files.get(each.id);
          if (its === undefined || String(its.version) !== each.version) return "changed";
          disk.trashed.push(its.text);
          disk.files.delete(each.id);
          return null;
        });
      case "note_flushed":
        disk.flushed.push(args["saved"] === true);
        return null;
      default:
        return ANSWERS[command] ?? null;
    }
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: (event: string, handler: () => void) => {
    const all = disk.handlers.get(event) ?? new Set();
    disk.handlers.set(event, all.add(handler));
    return Promise.resolve(() => all.delete(handler));
  },
}));

const { NotesArea } = await import("./NotesArea");
const { forgetSession } = await import("./useNotesArea");

const t = createTranslator("de");
const NAMES = ["Anna", "Berg", "Chor", "Dorf", "Eule", "Fluss"] as const;
/** What splitting and merging make. */
const MADE = ["Teil", "Alles"] as const;

function appWith(look: Look): AppSettings {
  return {
    settings: {
      language: "de",
      theme: "light",
      newNoteColor: "mint",
      colorNames: {},
      look,
      autostart: false,
      linkHints: disk.linkHints,
      ignoredLinkTitles: disk.ignored,
    },
    ready: true,
    theme: "light",
    look,
    language: "de",
    t,
    applySaved: () => undefined,
    applyAutostart: () => undefined,
    applyShortcut: () => undefined,
    applyUpdateChecks: () => undefined,
    applyKeepVersions: () => undefined,
    applyLockedMinutes: () => undefined,
    applyTextSize: () => undefined,
  };
}

let root: Root;
let container: HTMLDivElement;
let width = 1600;
/** So narrow that hangar shows one note at a time, the others waiting out of the page. */
const NARROW = 780;

async function pass(ms: number): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

async function draw(look: Look = "hangar"): Promise<void> {
  await act(async () => {
    root.render(
      <I18nContext.Provider value={t}>
        <NotesArea app={appWith(look)} />
      </I18nContext.Provider>,
    );
    await vi.advanceTimersByTimeAsync(50);
  });
}

async function start(look: Look = "hangar"): Promise<void> {
  container = document.createElement("div");
  document.body.append(container);
  root = createRoot(container);
  await draw(look);
}

function stop(): void {
  act(() => {
    root.unmount();
  });
  container.remove();
}

/** The window is closed and opened again: what it holds in memory is gone. */
async function restart(): Promise<void> {
  stop();
  // `forgetSession` also forgets what is kept for the next start, which this is.
  const kept = localStorage.getItem(PANES_KEY);
  forgetSession();
  if (kept !== null) localStorage.setItem(PANES_KEY, kept);
  await start();
}

function one(selector: string, within: ParentNode = container): HTMLElement {
  const found = within.querySelector<HTMLElement>(selector);
  if (found === null) throw new Error(`nothing at ${selector}`);
  return found;
}

function rowOf(name: string): HTMLElement {
  const found = [...container.querySelectorAll<HTMLElement>(".note-row")].find(
    (each) => each.querySelector(".note-row-title")?.textContent === name,
  );
  if (found === undefined) throw new Error(`no row ${name}`);
  return found;
}

async function press(element: HTMLElement, init: MouseEventInit = {}): Promise<void> {
  act(() => {
    element.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, ...init }));
  });
  await pass(0);
}

async function resize(to: number): Promise<void> {
  width = to;
  act(() => {
    window.dispatchEvent(new Event("resize"));
  });
  await pass(50);
}

/** The app asks for everything to be saved, as it does before it quits. */
async function quit(): Promise<void> {
  act(() => {
    fire("note-flush-requested");
  });
  await pass(0);
}

async function key(init: KeyboardEventInit, on: EventTarget = window): Promise<void> {
  act(() => {
    on.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
  });
  await pass(40);
}

const open = (name: string) => press(rowOf(name));
const beside = (name: string) => press(rowOf(name), { altKey: true });

const panes = () => [...container.querySelectorAll<HTMLElement>(".note-pane")];
const layout = () => one("[data-panes]").dataset["panes"];
const labels = () => panes().map((pane) => pane.getAttribute("aria-label") ?? "");
const active = () => one(".note-pane[data-active]");
const activeLabel = () => active().getAttribute("aria-label");
/** The name of the note a pane shows, `null` for an empty one. */
const nameIn = (pane: HTMLElement): string | null =>
  [...NAMES, ...MADE].find((name) => {
    // The narrow layout names the note only for a screen reader while its first line does too.
    const title = pane.querySelector(".note-title")?.textContent;
    return (title ?? pane.getAttribute("aria-label")) === name;
  }) ?? null;
function paneOf(name: string): HTMLElement {
  const found = panes().find((pane) => nameIn(pane) === name);
  if (found === undefined) throw new Error(`${name} is in no pane`);
  return found;
}

function viewIn(pane: HTMLElement): EditorView {
  const view = EditorView.findFromDOM(one(".cm-content", pane));
  if (view === null) throw new Error("no editor");
  return view;
}
const textIn = (pane: HTMLElement) => viewIn(pane).state.doc.toString();
const textOf = (name: string) => disk.files.get(name)?.text ?? "";

/** Types at the end of the note in a pane, as a person does: the focus goes there first. */
async function type(pane: HTMLElement, text: string): Promise<void> {
  const view = viewIn(pane);
  act(() => {
    pane.querySelector<HTMLElement>(".cm-content")?.focus();
    view.dispatch({
      changes: { from: view.state.doc.length, insert: text },
      userEvent: "input.type",
    });
  });
  await pass(0);
}

async function choose(target: string, zone: number): Promise<void> {
  await press(one(".layout-button", active()));
  const all = one(`[data-snap-layout="${target}"]`).querySelectorAll<HTMLElement>(".snap-zone");
  const found = all[zone];
  if (found === undefined) throw new Error(`no zone ${String(zone)} of ${target}`);
  await press(found);
}

/** The labels of the View menu, those marked with `*` checked. */
async function viewMenu(): Promise<Map<string, HTMLElement>> {
  await press(one(".nav-head .menu-button"));
  await pass(40);
  const group = [...container.querySelectorAll<HTMLElement>(".menu-panel button")].find(
    (each) => each.querySelector(".menu-label")?.textContent === t("menu.view"),
  );
  await press(group ?? container);
  return new Map(
    [...container.querySelectorAll<HTMLElement>(".menu-panel:not(.menu-root) .menu-item")].map(
      (each) => [each.querySelector(".menu-label")?.textContent ?? "", each],
    ),
  );
}

/** Shows the note of the pane in use as task board (ADR 0077), or as text again. */
async function toggleBoard(): Promise<void> {
  const item = (await viewMenu()).get(t("board.title"));
  await press(item ?? container);
  await pass(50);
}
const boardIn = (pane: HTMLElement) => pane.querySelector<HTMLElement>(".task-board");

/** Types a new card on the board in a pane and leaves the field open with it. */
async function typeCard(pane: HTMLElement, text: string): Promise<void> {
  if (pane.querySelector(".board-field") === null) await press(one(".board-add", pane));
  const field = one(".board-field", pane);
  if (!(field instanceof HTMLInputElement)) throw new Error("no field");
  act(() => {
    field.focus();
    field.value += text;
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await pass(0);
}

const warning = () => container.querySelector(".notes-stuck")?.textContent ?? "";
const closeOf = (pane: HTMLElement) => press(one(`[aria-label="${t("panes.close")}"]`, pane));

function changeOutside(name: string, line: string): void {
  const file = disk.files.get(name);
  if (file === undefined) return;
  file.text += line;
  file.version += 1;
  fire("notes-changed");
}

/** The inbox appends to a note's file (ADR 0068). */
function appendOutside(name: string, line: string): void {
  const file = disk.files.get(name);
  if (file === undefined) return;
  file.text = `${file.text.trimEnd()}\n\n${line}\n`;
  file.version += 1;
  fire("notes-changed");
}

// happy-dom tells a moved selection at once, in the middle of the editor's own update; a browser
// tells it afterwards. The editor needs none of it here.
const hold = (event: Event) => {
  event.stopImmediatePropagation();
};

beforeEach(() => {
  document.addEventListener("selectionchange", hold, true);
  Reflect.set(globalThis, "IS_REACT_ACT_ENVIRONMENT", true);
  vi.useFakeTimers();
  width = 1600;
  vi.spyOn(window, "innerWidth", "get").mockImplementation(() => width);
  localStorage.clear();
  disk.files = new Map(NAMES.map((name) => [name, { title: name, text: `${name}\n`, version: 1 }]));
  disk.broken = false;
  disk.slow = () => 0;
  disk.flushed = [];
  disk.deleted = [];
  disk.trashed = [];
  disk.creates = 0;
  disk.copied = [];
  disk.snippets = [];
  disk.linkHints = false;
  disk.ignored = [];
  disk.undos = [];
  disk.mergeRefused = null;
  forgetSession();
});

afterEach(() => {
  stop();
  document.removeEventListener("selectionchange", hold, true);
  disk.handlers.clear();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("notes side by side: opening", () => {
  it("shows one note as ever, and the next one in its place", async () => {
    await start();
    await open("Anna");
    await open("Berg");
    expect(layout()).toBe("single");
    expect(labels()).toEqual(["Berg"]);
    expect(container.querySelector(".pane-splitter")).toBeNull();
  });

  it("opens beside with Alt+click, Alt+Enter and the row's menu, up to four", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    expect(layout()).toBe("pair");
    expect(activeLabel()).toBe("Berg, rechts");
    await key({ key: "Enter", altKey: true }, rowOf("Chor"));
    expect(layout()).toBe("mainStack");
    act(() => {
      rowOf("Dorf").dispatchEvent(
        new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
      );
    });
    const item = [...document.querySelectorAll<HTMLElement>(".popup-menu button")].find((each) =>
      each.textContent.includes(t("panes.beside")),
    );
    await press(item ?? container);
    expect(layout()).toBe("quad");
    expect(panes().map(nameIn).sort()).toEqual(["Anna", "Berg", "Chor", "Dorf"]);
    expect(activeLabel()).toBe("Dorf, unten rechts");
  });

  it("never shows a note twice: the pane that has it gets the focus", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await open("Anna");
    expect(layout()).toBe("pair");
    expect(activeLabel()).toBe("Anna, links");
    await beside("Berg");
    expect(layout()).toBe("pair");
    expect(activeLabel()).toBe("Berg, rechts");
  });

  it("says where a note shows in its row", async () => {
    await start();
    await open("Anna");
    expect(rowOf("Anna").querySelector(".layout-glyph")).toBeNull();
    await beside("Berg");
    expect(rowOf("Berg").querySelector(".layout-glyph")?.getAttribute("aria-label")).toBe(
      t("panes.at", { zone: t("zone.right") }),
    );
    expect(rowOf("Chor").querySelector(".layout-glyph")).toBeNull();
  });
});

describe("notes side by side: text is never lost", () => {
  it("saves each note on its own and writes all of them before quitting", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    act(() => {
      fire("note-flush-requested");
    });
    await pass(0);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(textOf("Berg")).toBe("Berg\nzwei");
    expect(disk.flushed).toEqual([true]);
  });

  it("does not quit as saved while one of them could not be written", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "eins");
    disk.broken = true;
    act(() => {
      fire("note-flush-requested");
    });
    await pass(0);
    expect(disk.flushed).toEqual([false]);
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
    expect(paneOf("Anna").querySelector(".note-unsaved")).not.toBeNull();
    expect(paneOf("Berg").querySelector(".note-unsaved")).toBeNull();
  });

  it("keeps a pane that cannot be saved instead of closing it", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "eins");
    disk.broken = true;
    await closeOf(paneOf("Anna"));
    expect(layout()).toBe("pair");
    expect(activeLabel()).toBe("Anna, links");
    expect(container.textContent).toContain(t("notes.leaveUnsaved"));
    disk.broken = false;
    await closeOf(paneOf("Anna"));
    expect(labels()).toEqual(["Berg"]);
    expect(textOf("Anna")).toBe("Anna\neins");
  });

  it("closes a pane once, however often it is asked while its save takes time", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await beside("Chor");
    await type(paneOf("Chor"), "x");
    disk.slow = () => 30;
    const pane = paneOf("Chor");
    await closeOf(pane);
    await closeOf(pane);
    await pass(500);
    expect(panes().map(nameIn).sort()).toEqual(["Anna", "Berg"]);
    expect(textOf("Chor")).toBe("Chor\nx");
  });

  it("keeps the text when two notes are clicked in a row before the warning shows", async () => {
    await start();
    await open("Anna");
    await type(paneOf("Anna"), "x");
    disk.broken = true;
    disk.slow = () => 200;
    await open("Berg");
    await open("Chor");
    await pass(1000);
    expect(textIn(active())).toBe("Anna\nx");
    expect(container.textContent).toContain(t("notes.leaveUnsaved"));
  });

  it("keeps what was typed while the open note is opened once more on a slow disk", async () => {
    await start();
    await open("Anna");
    disk.slow = (command) => (command === "write_note" ? 1500 : 0);
    await type(active(), "eins");
    await open("Anna");
    // Its own save is asked for while the first one is still on its way.
    await type(active(), " zwei");
    await pass(10_000);
    expect(textIn(active())).toBe("Anna\neins zwei");
    expect(textOf("Anna")).toBe("Anna\neins zwei");
  });

  it("tells a change from outside in the pane it is about", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "meins");
    await type(paneOf("Berg"), "");
    changeOutside("Anna", "außen");
    await pass(2000);
    expect(textIn(paneOf("Anna"))).toBe("Anna\nmeins");
    expect(textOf("Anna")).toBe("Anna\naußen");
    expect(paneOf("Anna").querySelector(".note-unsaved")).not.toBeNull();
    changeOutside("Berg", "neu");
    await pass(2000);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nneu");
  });

  it("empties only the pane of a deleted note", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "eins");
    await key({ key: "Delete" }, rowOf("Berg"));
    await pass(100);
    expect(disk.deleted).toEqual(["Berg"]);
    expect(layout()).toBe("pair");
    expect(labels().sort()).toEqual(["Anna, links", "rechts"]);
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
  });

  it.each(Array.from({ length: 16 }, (_, index) => index + 1))(
    "through random steps (seed %i)",
    async (seed) => {
      const roll = dice(seed);
      await start();
      await open("Anna");
      const typed = new Map<string, string>();
      const past: string[] = [];
      let count = 0;
      disk.slow = () => (roll(3) === 0 ? roll(40) : 0);
      const anyPane = () => panes()[roll(panes().length)] ?? one(".note-pane");
      const anyName = () => NAMES[roll(NAMES.length)] ?? "Anna";

      /** What stands in the open field of a pane's task board. */
      const typedOn = (pane: HTMLElement) =>
        pane.querySelector<HTMLInputElement>(".board-field")?.value ?? "";

      /** Every typed word is in its own note, on disk or still in its pane, and in no other. */
      const check = (when: string) => {
        const shown = panes().map(nameIn);
        const names = shown.filter((name) => name !== null);
        expect(new Set(names).size, `${when}: a note twice`).toBe(names.length);
        for (const pane of panes()) {
          const name = nameIn(pane);
          const editors = pane.querySelectorAll(".cm-editor").length;
          if (name === null) expect(editors, `${when}: editors`).toBeLessThanOrEqual(1);
          else {
            expect(editors, `${when}: editors of ${name}`).toBe(1);
            expect(textIn(pane), `${when}: the text of ${name}`).toMatch(new RegExp(`^${name}\n`));
          }
        }
        for (const [word, name] of typed) {
          const holders = [
            ...[...disk.files].filter(([, file]) => file.text.includes(word)).map(([id]) => id),
            ...panes()
              .filter((pane) => nameIn(pane) !== null && textIn(pane).includes(word))
              .map(nameIn),
            ...panes()
              .filter((pane) => typedOn(pane).includes(word))
              .map(nameIn),
          ];
          expect(
            holders.filter((holder) => holder !== name),
            `${when}: ${word} is in another note`,
          ).toEqual([]);
          // In a narrow window the other panes are out of the page; their text is looked for again
          // once it is wide.
          if (width > NARROW) {
            expect(holders.length, `${when}: ${word} of ${name} is gone`).toBeGreaterThan(0);
          }
        }
      };

      for (let step = 0; step < 45; step += 1) {
        // A second try within 10 s leaves without the text on purpose; this person waits.
        const warned = container.querySelector(".notes-stuck") !== null;
        if (warned || disk.broken || roll(6) === 0) await pass(11_000);
        const what = roll(18);
        const name = anyName();
        const pane = anyPane();
        past.push(`${String(what)}:${name}`);
        if (what < 4 && nameIn(pane) !== null) {
          const word = `<${String((count += 1))}>`;
          typed.set(word, nameIn(pane) ?? "");
          if (boardIn(pane) === null) await type(pane, word);
          else await typeCard(pane, word);
        } else if (what === 4) await open(name);
        else if (what === 5) await beside(name);
        else if (what === 6 && width > NARROW && layout() !== "single") await closeOf(pane);
        else if (
          what === 7 &&
          width > NARROW &&
          active().querySelector(".layout-button") !== null
        ) {
          const target = (["single", "pair", "triple", "mainStack", "quad", "rows"] as const)[
            roll(6)
          ];
          await choose(target ?? "pair", 0);
        } else if (what === 8) changeOutside(name, `[außen ${String(step)}]`);
        else if (what === 9) disk.broken = !disk.broken;
        else if (what === 10) await key({ key: "F6", shiftKey: roll(2) === 0 });
        else if (what === 11) await resize(width > NARROW ? NARROW : 1600);
        else if (what === 12 && container.querySelector('[data-action="back"]') !== null) {
          await press(one('[data-action="back"]'));
        } else if (what === 13) {
          const word = `<${String((count += 1))}>`;
          typed.set(word, name);
          appendOutside(name, word);
        } else if (what === 14) await key({ key: "F11" });
        else if (what > 15 && container.querySelector(".nav-head .menu-button") !== null) {
          await toggleBoard();
        } else await pass(roll(900));
        check(`seed ${String(seed)}, step ${String(step)} (${past.slice(-6).join(" ")})`);
      }

      await resize(1600);
      check("wide again");

      // Quitting: whatever is not in conflict is on disk, and the answer says whether all of it is.
      disk.broken = false;
      await pass(1000);
      act(() => {
        fire("note-flush-requested");
      });
      await pass(1000);
      const onDisk = [...typed].every(([word, name]) => textOf(name).includes(word));
      expect(disk.flushed.at(-1)).toBe(onDisk);
      check("at the end");
    },
  );
});

describe("notes side by side: in a narrow window", () => {
  const back = () => press(one('[data-action="back"]'));
  const sight = () => one(".note-pane");
  /** The one note in sight, with its one editor. */
  const only = (name: string) => {
    expect(panes().map(nameIn)).toEqual([name]);
    expect(container.querySelectorAll(".cm-editor")).toHaveLength(1);
    return textIn(sight());
  };
  it("shows the other note's own text after going back to the list", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await resize(NARROW);
    expect(only("Berg")).toBe("Berg\n");
    await back();
    await open("Anna");
    expect(only("Anna")).toBe("Anna\n");
    await type(sight(), "eins");
    await back();
    await open("Berg");
    expect(only("Berg")).toBe("Berg\n");
    await type(sight(), "zwei");
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(textOf("Berg")).toBe("Berg\nzwei");
  });

  it("keeps the notes apart when the window goes narrow and wide again", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    for (const word of ["eins", "zwei"]) {
      await resize(NARROW);
      await open("Anna");
      expect(only("Anna")).not.toContain("Berg");
      await type(sight(), word);
      await open("Berg");
      expect(only("Berg")).not.toContain("Anna");
      await resize(1600);
      expect(panes().every((pane) => pane.querySelectorAll(".cm-editor").length === 1)).toBe(true);
      expect(activeLabel()).toBe("Berg, rechts");
    }
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neinszwei");
    expect(textOf("Berg")).toBe("Berg\n");
  });

  it("shows the note being written in when the window goes narrow after a restart", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await restart();
    await type(paneOf("Anna"), "eins");
    await resize(NARROW);
    expect(one("[data-pane]").dataset.pane).toBe("note");
    expect(only("Anna")).toBe("Anna\neins");
  });

  it("keeps the notes apart when another one is clicked while the first is still read", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await resize(NARROW);
    disk.slow = (command) => (command === "read_note" ? 200 : 0);
    await open("Chor");
    await open("Anna");
    await pass(1000);
    expect(only("Anna")).toBe("Anna\n");
    await type(sight(), "neu");
    await pass(1000);
    expect(NAMES.map(textOf)).toEqual(
      NAMES.map((name) => (name === "Anna" ? "Anna\nneu" : `${name}\n`)),
    );
  });
});

describe("notes side by side: several notes that cannot be saved", () => {
  const trash = () => press(one(`.nav [aria-label="${t("notes.trash")}"]`));
  const inTrash = () => container.querySelector("[data-panes]") === null;

  async function stuck(): Promise<void> {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    disk.broken = true;
  }

  it("never drops the text of a note the warning did not name", async () => {
    await stuck();
    await trash();
    expect(warning()).toContain("Anna: ");
    await pass(1000);
    await closeOf(paneOf("Anna"));
    expect(labels()).toEqual(["Berg"]);
    await type(paneOf("Berg"), "drei");
    await open("Chor");
    expect(textIn(active())).toBe("Berg\nzweidrei");
    expect(warning()).toContain(t("notes.leaveUnsaved"));
    await pass(1000);
    await open("Chor");
    expect(labels()).toEqual(["Chor"]);
  });

  it("names one after the other and leaves once each was named", async () => {
    await stuck();
    await trash();
    await pass(1000);
    await trash();
    expect(inTrash()).toBe(false);
    expect(warning()).toContain("Berg: ");
    expect(activeLabel()).toBe("Berg, rechts");
    await pass(1000);
    await trash();
    expect(inTrash()).toBe(true);
  });
});

describe("notes side by side: a new note that could not be made", () => {
  const draft = () => press(one('[data-focus-id="new"]'));
  const made = () => [...disk.files].find(([id]) => id.startsWith("neu"))?.[1].text;

  async function typed(): Promise<void> {
    await start();
    disk.broken = true;
    await draft();
    await type(active(), "Idee");
  }

  it("stays with a warning, and goes without its text on the second try", async () => {
    await typed();
    await open("Anna");
    expect(textIn(active())).toBe("Idee");
    expect(warning()).toContain(t("notes.leaveUnsaved"));
    await pass(1000);
    await open("Anna");
    expect(labels()).toEqual(["Anna"]);
    expect(warning()).toBe("");
  });

  it("is made on leaving once the disk has room again", async () => {
    await typed();
    disk.broken = false;
    await open("Anna");
    expect(labels()).toEqual(["Anna"]);
    expect(made()).toBe("Idee");
    expect(container.querySelector("[role='alert']")).toBeNull();
  });

  it('is made by "Try again" in the notice', async () => {
    await typed();
    disk.broken = false;
    const again = [...container.querySelectorAll<HTMLElement>("[role='alert'] button")].find(
      (each) => each.textContent === t("notes.retry"),
    );
    await press(again ?? container);
    expect(made()).toBe("Idee");
    expect(container.querySelector("[role='alert']")).toBeNull();
    expect(container.textContent).not.toContain(t("notes.heldHint"));
  });

  it("does not count as saved on quitting until it is on disk", async () => {
    await typed();
    await quit();
    expect(disk.flushed).toEqual([false]);
    expect(textIn(active())).toBe("Idee");
    disk.broken = false;
    await quit();
    expect(disk.flushed).toEqual([false, true]);
    expect(made()).toBe("Idee");
  });

  it("goes quietly while it is empty", async () => {
    await start();
    disk.broken = true;
    await draft();
    await quit();
    await open("Anna");
    expect(disk.flushed).toEqual([true]);
    expect(labels()).toEqual(["Anna"]);
    expect(container.querySelector("[role='alert']")).toBeNull();
  });

  it("keeps what was typed while the next note was read", async () => {
    await start();
    disk.broken = true;
    await draft();
    disk.slow = (command) => (command === "read_note" ? 200 : 0);
    await open("Anna");
    await type(active(), "Idee");
    await pass(1000);
    expect(textIn(active())).toBe("Idee");
    expect(warning()).toContain(t("notes.leaveUnsaved"));
  });

  it("warns again after its text was left for the trash and is on screen once more", async () => {
    await typed();
    const trash = () => press(one(`.nav [aria-label="${t("notes.trash")}"]`));
    await trash();
    await pass(1000);
    await trash();
    expect(container.querySelector("[data-panes]")).toBeNull();
    await press(
      [...container.querySelectorAll<HTMLElement>(".nav button")].find(
        (each) => each.querySelector(".nav-label")?.textContent === t("note.allNotes"),
      ) ?? container,
    );
    await pass(50);
    expect(textIn(active())).toBe("Idee");
    await open("Anna");
    expect(textIn(active())).toBe("Idee");
    disk.broken = false;
    await open("Anna");
    expect(made()).toBe("Idee");
  });
});

describe("notes side by side: typing while the note is left", () => {
  /** Only `command` takes its time. */
  const slowly = (command: string, ms = 200) => {
    disk.slow = (each) => (each === command ? ms : 0);
  };
  const made = () => [...disk.files].find(([id]) => id.startsWith("neu"))?.[1].text;
  const trash = () => press(one(`.nav [aria-label="${t("notes.trash")}"]`));

  it("keeps the note open when what was typed during the reading cannot be saved", async () => {
    await start();
    await open("Anna");
    slowly("read_note");
    await open("Berg");
    await type(active(), "eins");
    disk.broken = true;
    await pass(1000);
    expect(textIn(active())).toBe("Anna\neins");
    expect(warning()).toContain(t("notes.leaveUnsaved"));
    await pass(11_000);
    await open("Berg");
    await pass(1000);
    expect(textIn(active())).toBe("Anna\neins");
    disk.broken = false;
    await open("Berg");
    await pass(1000);
    expect(textIn(active())).toBe("Berg\n");
    expect(textOf("Anna")).toBe("Anna\neins");
  });

  it("writes what was typed during the reading, also when typing goes on at once", async () => {
    await start();
    await open("Anna");
    slowly("read_note");
    await open("Berg");
    await type(active(), "eins");
    await pass(250);
    await type(active(), "zwei");
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(textOf("Berg")).toBe("Berg\nzwei");
  });

  it.each([
    ["another note opens", () => open("Berg")],
    ["the list comes back", () => press(one('[data-action="back"]'))],
    ["the trash opens", trash],
    ["the app quits", quit],
  ] as const)("writes what is typed during the last save when %s", async (_, leave) => {
    await start();
    await resize(NARROW);
    await open("Anna");
    await type(one(".note-pane"), "eins");
    slowly("write_note");
    await leave();
    await type(one(".note-pane"), "zwei");
    await pass(450);
    expect(textOf("Anna")).toBe("Anna\neinszwei");
    expect(disk.flushed.every(Boolean)).toBe(true);
  });

  it("does not empty the pane another note was opened in while the list was asked for", async () => {
    await start();
    await resize(NARROW);
    await open("Anna");
    await type(one(".note-pane"), "eins");
    slowly("write_note");
    await press(one('[data-action="back"]'));
    await open("Berg");
    await pass(1000);
    expect(textIn(one(".note-pane"))).toBe("Berg\n");
    expect(textOf("Anna")).toBe("Anna\neins");
  });

  it("puts a draft's text into the new note, not into the one read meanwhile", async () => {
    await start();
    await press(one('[data-focus-id="new"]'));
    disk.slow = (each) => (each === "read_note" || each === "create_note" ? 200 : 0);
    await open("Berg");
    await type(active(), "Idee");
    await pass(1000);
    expect(textIn(active())).toBe("Berg\n");
    expect(made()).toBe("Idee");
    expect(textOf("Berg")).toBe("Berg\n");
  });

  it("does not make a draft after all that was left without its text", async () => {
    await start();
    disk.broken = true;
    await press(one('[data-focus-id="new"]'));
    await type(active(), "Idee");
    await trash();
    await pass(1000);
    await trash();
    expect(container.querySelector("[data-panes]")).toBeNull();
    const before = disk.creates;
    disk.broken = false;
    await quit();
    expect(disk.creates).toBe(before);
    expect(disk.flushed).toEqual([true]);
  });
});

describe("notes side by side: a text left behind that is on screen again", () => {
  const trash = () => press(one(`.nav [aria-label="${t("notes.trash")}"]`));
  async function there(): Promise<void> {
    await pass(1000);
    await trash();
    await pass(1000);
    await trash();
    expect(container.querySelector("[data-panes]")).toBeNull();
  }
  async function back(): Promise<void> {
    const all = [...container.querySelectorAll<HTMLElement>(".nav button")].find(
      (each) => each.querySelector(".nav-label")?.textContent === t("note.allNotes"),
    );
    await press(all ?? container);
    await pass(50);
  }

  it("is saved after all once that works", async () => {
    await start();
    await open("Anna");
    await type(active(), "eins");
    disk.broken = true;
    await there();
    disk.broken = false;
    await back();
    expect(textIn(active())).toBe("Anna\neins");
    await open("Berg");
    await pass(100);
    expect(textOf("Anna")).toBe("Anna\neins");
  });

  it("warns again while the change outside stands", async () => {
    await start();
    await open("Anna");
    await type(active(), "eins");
    changeOutside("Anna", "draussen");
    await there();
    await back();
    await quit();
    expect(disk.flushed).toEqual([false]);
    await open("Berg");
    expect(warning()).toContain(t("notes.leaveUnsaved"));
    expect(textIn(active())).toBe("Anna\neins");
  });
});

describe("notes side by side: deleting a note while it is typed in", () => {
  it("takes every word into the trash and leaves nothing waiting", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Berg"), "eins");
    disk.slow = (command) => (command === "write_note" ? 200 : 0);
    await key({ key: "Delete" }, rowOf("Berg"));
    await type(paneOf("Berg"), "zwei");
    await pass(2000);
    expect(disk.deleted).toEqual(["Berg"]);
    expect(disk.trashed).toEqual(["Berg\neinszwei"]);
    expect(labels().sort()).toEqual(["Anna, links", "rechts"]);
    await open("Chor");
    await pass(100);
    expect(labels().sort()).toEqual(["Anna, links", "Chor, rechts"]);
    expect(warning()).toBe("");
    expect(container.querySelector("[role='alert']")).toBeNull();
  });

  it("stays with its text when what was typed meanwhile cannot be saved, and copies it", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Berg"), "eins");
    disk.slow = (command) => (command === "write_note" ? 200 : 0);
    await key({ key: "Delete" }, rowOf("Berg"));
    await type(paneOf("Berg"), "zwei");
    await pass(100);
    disk.broken = true;
    await pass(1000);
    expect(disk.deleted).toEqual([]);
    expect(textIn(paneOf("Berg"))).toBe("Berg\neinszwei");
    await open("Chor");
    await pass(1000);
    expect(warning()).toContain(t("notes.leaveUnsaved"));
    const copy = [...container.querySelectorAll("button")].find(
      (each) => each.textContent === t("notes.copyMarkdown"),
    );
    await press(copy ?? container);
    expect(disk.copied).toEqual(["Berg\neinszwei"]);
  });
});

describe("notes side by side: onto the desktop, and on with something else", () => {
  async function going(): Promise<void> {
    await start();
    await open("Anna");
    await beside("Berg");
    disk.slow = (command) => (command === "to_desktop" ? 400 : 0);
    await press(one(".hangar-desktop", paneOf("Anna")));
  }
  const onDesktop = () =>
    panes().filter((pane) => pane.querySelector(".on-desktop:not([hidden])") !== null);

  it("shows it as being there, and takes no more text on the way", async () => {
    await going();
    expect(viewIn(paneOf("Anna")).state.readOnly).toBe(true);
    await pass(1000);
    expect(onDesktop().map(nameIn)).toEqual(["Anna"]);
  });

  it("stays closed when its pane was closed", async () => {
    await going();
    await closeOf(paneOf("Anna"));
    await pass(1000);
    expect(labels()).toEqual(["Berg"]);
    await open("Anna");
    await pass(100);
    expect(labels()).toEqual(["Anna"]);
    expect(onDesktop()).toHaveLength(1);
  });

  it("leaves another note in that pane alone", async () => {
    await going();
    act(() => {
      one(".cm-content", paneOf("Anna")).focus();
    });
    await open("Chor");
    await type(paneOf("Chor"), "eins");
    await pass(1000);
    expect(onDesktop()).toHaveLength(0);
    expect(textIn(paneOf("Chor"))).toBe("Chor\neins");
    expect(textOf("Chor")).toBe("Chor\neins");
  });

  it("keeps the second of two on their way closed to text", async () => {
    await start();
    await open("Anna");
    let asked = 0;
    disk.slow = (command) => (command !== "to_desktop" ? 0 : (asked += 1) === 1 ? 300 : 900);
    await press(one(".hangar-desktop", active()));
    await open("Berg");
    await press(one(".hangar-desktop", active()));
    await pass(500);
    expect(viewIn(paneOf("Berg")).state.readOnly).toBe(true);
    await pass(1000);
    expect(onDesktop().map(nameIn)).toEqual(["Berg"]);
  });

  it("leaves a new note in that pane alone", async () => {
    await going();
    disk.slow = (command) => (command === "create_note" ? 700 : 0);
    act(() => {
      one(".cm-content", paneOf("Anna")).focus();
    });
    await press(one('[data-focus-id="new"]'));
    await type(active(), "Idee");
    await pass(1000);
    expect(onDesktop()).toHaveLength(0);
    expect(textIn(active())).toBe("Idee");
    expect([...disk.files].find(([id]) => id.startsWith("neu"))?.[1].text).toBe("Idee");
  });
});

describe("notes side by side: renaming while a note is read or another one opens", () => {
  async function rename(title: string): Promise<void> {
    // Once the opened note has taken the focus.
    await pass(40);
    await key({ key: "F2" }, document.body);
    const field = one(`[aria-label="${t("notes.newTitle")}"]`);
    if (!(field instanceof HTMLInputElement)) throw new Error("no field");
    field.value = title;
    await key({ key: "Enter" }, field);
  }

  it("keeps what is typed while the open note is read again", async () => {
    await start();
    await open("Anna");
    disk.slow = (command) => (command === "read_note" ? 500 : 0);
    await open("Anna");
    await rename("Dora");
    await type(active(), "wort");
    await pass(2000);
    expect(textIn(active())).toBe("Anna\nwort");
    expect(textOf("Anna")).toBe("Anna\nwort");
    expect(activeLabel()).toBe("Dora");
  });

  it("never gives the renamed note the pane another one took meanwhile", async () => {
    await start();
    await open("Anna");
    disk.slow = (command) => (command === "rename_note" ? 500 : 0);
    await rename("Dora");
    await open("Berg");
    await pass(1000);
    expect(activeLabel()).toBe("Berg");
    await type(active(), "wort");
    await pass(1000);
    expect(textOf("Berg")).toBe("Berg\nwort");
    expect(textOf("Anna")).toBe("Anna\n");
  });
});

describe("notes side by side: dragging a head", () => {
  /** The area as wide and high as in the app: the page of the tests has no layout. */
  function measured(): void {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (
      this: Element,
    ) {
      return this.hasAttribute("data-panes") ? new DOMRect(400, 0, 1200, 800) : new DOMRect();
    });
  }

  const at = (type: string, x: number, y: number) =>
    new PointerEvent(type, {
      bubbles: true,
      cancelable: true,
      button: 0,
      pointerId: 1,
      pointerType: "mouse",
      clientX: x,
      clientY: y,
    });

  async function dragOnto(
    from: HTMLElement,
    to: { x: number; y: number },
    start = { x: 1300, y: 20 },
  ): Promise<void> {
    act(() => {
      from.dispatchEvent(at("pointerdown", start.x, start.y));
    });
    act(() => {
      window.dispatchEvent(at("pointermove", to.x, to.y));
    });
    act(() => {
      window.dispatchEvent(at("pointerup", to.x, to.y));
    });
    await pass(50);
  }
  const dragHead = (
    pane: HTMLElement,
    to: { x: number; y: number },
    start?: { x: number; y: number },
  ) => dragOnto(one(".note-title", pane), to, start);

  async function two(): Promise<void> {
    measured();
    await start();
    await open("Anna");
    await beside("Berg");
  }

  it.each([
    ["the left head", "Anna", { x: 450, y: 20 }],
    ["the right head", "Berg", { x: 1560, y: 20 }],
  ])("changes nothing when %s only trembles", async (_, name, start) => {
    await two();
    for (const step of [-9, 9]) {
      await dragHead(paneOf(name), { x: start.x + step, y: start.y }, start);
      expect(layout()).toBe("pair");
      expect(labels().sort()).toEqual(["Anna, links", "Berg, rechts"]);
    }
    // At the edge of its own pane, too.
    await dragHead(paneOf(name), { x: start.x, y: 790 }, start);
    expect(labels().sort()).toEqual(["Anna, links", "Berg, rechts"]);
  });

  it.each([
    ["the head", 20],
    ["the middle", 400],
    ["the lower edge", 790],
  ])("swaps over %s of the other pane, never splits", async (_, y) => {
    await two();
    await dragHead(paneOf("Berg"), { x: 410, y });
    expect(layout()).toBe("pair");
    expect(labels().sort()).toEqual(["Anna, rechts", "Berg, links"]);
    await dragHead(paneOf("Berg"), { x: 1590, y }, { x: 450, y: 20 });
    expect(labels().sort()).toEqual(["Anna, links", "Berg, rechts"]);
  });

  it("moves a note of the list that shows already, without an empty pane", async () => {
    await two();
    await dragOnto(rowOf("Anna"), { x: 1590, y: 400 }, { x: 100, y: 300 });
    expect(layout()).toBe("pair");
    expect(labels().sort()).toEqual(["Anna, rechts", "Berg, links"]);
    await closeOf(paneOf("Berg"));
    await dragOnto(rowOf("Anna"), { x: 1590, y: 400 }, { x: 100, y: 300 });
    expect(layout()).toBe("single");
    // Another note still splits it there.
    await dragOnto(rowOf("Chor"), { x: 1590, y: 400 }, { x: 100, y: 300 });
    expect(labels().sort()).toEqual(["Anna, links", "Chor, rechts"]);
  });

  it("shows the bar with the layouts once the pointer left the head", async () => {
    await two();
    const head = one(".hangar-head", paneOf("Berg"));
    let under: Element = head;
    Reflect.set(document, "elementFromPoint", () => under);
    try {
      act(() => {
        head.dispatchEvent(at("pointerdown", 1300, 20));
      });
      act(() => {
        window.dispatchEvent(at("pointermove", 1310, 20));
      });
      expect(container.querySelector(".snap-bar, .snap-preview")).toBeNull();
      under = one(".note-body", paneOf("Berg"));
      act(() => {
        window.dispatchEvent(at("pointermove", 1310, 300));
      });
      expect(container.querySelector(".snap-bar")).not.toBeNull();
      // Its own pane is no place to go.
      expect(container.querySelector(".snap-preview")).toBeNull();
      act(() => {
        window.dispatchEvent(at("pointerup", 1310, 300));
      });
      await pass(50);
    } finally {
      Reflect.deleteProperty(document, "elementFromPoint");
    }
    expect(labels().sort()).toEqual(["Anna, links", "Berg, rechts"]);
  });

  async function search(text: string): Promise<void> {
    const field = one("input[type='search'], .search input");
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, text);
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await pass(1000);
  }

  it("swaps two notes, also while the list has none of them", async () => {
    measured();
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Berg"), "x");
    await dragHead(paneOf("Berg"), { x: 700, y: 400 });
    expect(labels().sort()).toEqual(["Anna, rechts", "Berg, links"]);
    await search("nirgends");
    expect(container.querySelectorAll(".note-row")).toHaveLength(0);
    await dragHead(paneOf("Berg"), { x: 1300, y: 400 });
    expect(labels().sort()).toEqual(["Anna, links", "Berg, rechts"]);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nx");
  });

  it("moves a new note that is not in the list yet", async () => {
    measured();
    await start();
    await open("Anna");
    await choose("pair", 1);
    await press(one(".pane-empty button"));
    expect(activeLabel()).toBe(`${t("notes.quickNote")}, links`);
    await dragHead(active(), { x: 1300, y: 400 });
    expect(activeLabel()).toBe(`${t("notes.quickNote")}, rechts`);
  });
});

describe("notes side by side: the person's steps", () => {
  it("swaps two notes through the picker and keeps what was typed", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Berg"), "x");
    await choose("pair", 0);
    expect(labels().sort()).toEqual(["Anna, rechts", "Berg, links"]);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nx");
  });

  it("goes from pane to pane with F6 and shows one large with Shift+F11", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await key({ key: "F6" });
    expect(activeLabel()).toBe("Anna, links");
    expect(active().contains(document.activeElement)).toBe(true);
    await key({ key: "F6", shiftKey: true });
    expect(activeLabel()).toBe("Berg, rechts");
    await key({ key: "F11", shiftKey: true });
    expect(paneOf("Anna").inert).toBe(true);
    expect(paneOf("Berg").inert).toBe(false);
    await key({ key: "F11", shiftKey: true });
    expect(paneOf("Anna").inert).toBe(false);
  });

  it("makes a note large by a double click on its head, not on its buttons", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    const twice = (on: HTMLElement) => {
      act(() => {
        on.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
      });
    };
    twice(one(".layout-button", active()));
    expect(container.querySelector(".behind")).toBeNull();
    twice(one(".note-title", active()));
    expect(container.querySelectorAll(".behind")).toHaveLength(1);
  });

  it("closes a pane and gives the others its room", async () => {
    await start();
    for (const name of ["Anna", "Berg", "Chor"]) {
      await (name === "Anna" ? open(name) : beside(name));
    }
    await closeOf(paneOf("Berg"));
    expect(layout()).toBe("pair");
    await closeOf(paneOf("Chor"));
    expect(layout()).toBe("single");
    expect(labels()).toEqual(["Anna"]);
  });

  it("offers a new note in an empty pane", async () => {
    await start();
    await open("Anna");
    await choose("pair", 1);
    const empty = panes().find((pane) => pane.querySelector(".pane-empty") !== null);
    expect(empty?.getAttribute("aria-label")).toBe("links");
    expect(empty?.textContent).toContain(t("panes.empty"));
    await press(one(".pane-empty button", empty));
    expect(container.querySelector(".pane-empty")).toBeNull();
    expect(activeLabel()).toContain("links");
  });
});

describe("notes side by side: a locked note's page", () => {
  it("opens alone, says so once, and the notes are there again after it", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Berg"), "x");
    const entry = (name: string) =>
      [...container.querySelectorAll<HTMLElement>(".nav button")].find(
        (each) => each.querySelector(".nav-label")?.textContent === name,
      ) ?? container;
    const told = () => container.textContent.includes(t("panes.alone"));
    await press(entry(t("locked.title")));
    await pass(100);
    expect(container.querySelector("[data-panes]")).toBeNull();
    expect(told()).toBe(true);
    await press(entry(t("note.allNotes")));
    await pass(100);
    expect(layout()).toBe("pair");
    expect(textIn(paneOf("Berg"))).toBe("Berg\nx");
  });
});

describe("notes side by side: in the menu", () => {
  it("offers the layouts with their pictures, and the keys once there are several", async () => {
    await start();
    await open("Anna");
    let items = await viewMenu();
    const pair = items.get(t("layout.pair"));
    expect(pair?.getAttribute("aria-checked")).toBe("false");
    expect(pair?.querySelector(".menu-picture")).not.toBeNull();
    expect(items.has(t("panes.next"))).toBe(false);
    await press(pair ?? container);
    expect(layout()).toBe("pair");
    items = await viewMenu();
    expect(items.get(t("layout.pair"))?.getAttribute("aria-checked")).toBe("true");
    expect(items.get(t("panes.next"))?.querySelector(".menu-hint")?.textContent).toBe("F6");
    expect(items.get(t("panes.large"))?.querySelector(".menu-hint")?.textContent).toBe(
      "Umschalt+F11",
    );
  });

  it("offers no layouts in paper", async () => {
    await start("paper");
    expect((await viewMenu()).has(t("layout.pair"))).toBe(false);
  });
});

describe("notes side by side: across a restart, and in the other look", () => {
  it("brings the layout and its notes back, and leaves out what is gone", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await beside("Chor");
    await restart();
    expect(layout()).toBe("mainStack");
    expect(labels().sort()).toEqual(["Anna, links", "Berg, oben rechts", "Chor, unten rechts"]);
    disk.files.delete("Berg");
    await restart();
    expect(layout()).toBe("pair");
    expect(panes().map(nameIn).sort()).toEqual(["Anna", "Chor"]);
    expect(container.querySelector("[role='alert']")).toBeNull();
  });

  it("stores neither titles nor text", async () => {
    disk.files.set("n1", { title: "Geheimer Titel", text: "Geheimer Text", version: 1 });
    await start();
    await open("Anna");
    await beside("Geheimer Titel");
    expect(readPanes().notes).toHaveLength(2);
    expect(localStorage.getItem(PANES_KEY)).not.toMatch(/Geheim/);
  });

  it("closes them saved for paper and has them again on the way back", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Anna"), "eins");
    await draw("paper");
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(container.querySelector("[data-panes]")).toBeNull();
    await draw("hangar");
    await pass(1000);
    expect(layout()).toBe("pair");
    expect(panes().map(nameIn).sort()).toEqual(["Anna", "Berg"]);
  });

  it("shows the focused note alone where the window is narrow, and all of them again", async () => {
    await start();
    await open("Anna");
    await beside("Berg");
    await type(paneOf("Berg"), "x");
    await resize(NARROW);
    expect(container.querySelector("[data-panes]")).toBeNull();
    expect(container.querySelectorAll(".cm-content")).toHaveLength(1);
    await resize(1600);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nx");
    expect(textIn(paneOf("Anna"))).toBe("Anna\n");
  });
});

describe("notes side by side: what acts on the pane in use, and on the others", () => {
  /** Anna on the left, Berg on the right and in use. */
  async function pair(): Promise<void> {
    await start();
    await open("Anna");
    await pass(50);
    await beside("Berg");
    // Its text has the focus now.
    await pass(50);
  }

  /** Lets a file from outside the app fall into the text of a pane. */
  async function dropFile(pane: HTMLElement): Promise<void> {
    const event = new Event("drop", { bubbles: true, cancelable: true });
    Object.defineProperties(event, {
      dataTransfer: { value: { files: [new File(["a"], "Plan.pdf")], types: ["Files"] } },
      clientX: { value: 0 },
      clientY: { value: 0 },
    });
    vi.spyOn(viewIn(pane), "posAtCoords").mockReturnValue(viewIn(pane).state.doc.length);
    act(() => {
      one(".cm-content", pane).dispatchEvent(event);
    });
    await pass(0);
  }

  const menuItem = (label: string) => {
    const found = [...document.querySelectorAll<HTMLElement>(".popup-menu button")].find((each) =>
      each.textContent.includes(label),
    );
    if (found === undefined) throw new Error(`no entry ${label}`);
    return found;
  };
  /** An entry of the menu of a row in the list. */
  async function inRowMenu(name: string, label: string): Promise<void> {
    act(() => {
      rowOf(name).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    });
    await pass(0);
    await press(menuItem(label));
    await pass(50);
  }
  const undo = async () => {
    const found = [...container.querySelectorAll<HTMLElement>(".notice-slot button")].find(
      (each) => each.textContent === t("notes.undo"),
    );
    await press(found ?? container);
    await pass(100);
  };

  it("attaches a dropped file to the note under the pointer, wherever the focus goes", async () => {
    await pair();
    disk.slow = (command) => (command === "add_note_file" ? 300 : 0);
    // Berg is in use, the file falls onto Anna.
    await dropFile(paneOf("Anna"));
    await type(paneOf("Berg"), "weiter");
    await pass(1000);
    expect(textOf("Anna")).toBe(`Anna\n[Plan.pdf](${ATTACHED})\n`);
    expect(textOf("Berg")).toBe("Berg\nweiter");
    // A file is no note: no layouts are offered and the notes stay where they are.
    expect(container.querySelector(".snap-bar")).toBeNull();
    expect(labels()).toEqual(["Anna, links", "Berg, rechts"]);
  });

  it("shows the attached files in the preview of each pane", async () => {
    const link = `[Plan.pdf](${ATTACHED})`;
    disk.files.set("Berg", { title: "Berg", text: `Berg\n\n${link}\n`, version: 1 });
    await pair();
    await press(one(`[aria-label="${t("notes.preview")}"]`, paneOf("Berg")));
    await vi.dynamicImportSettled();
    await pass(300);
    await open("Anna");
    await pass(300);
    expect(paneOf("Berg").querySelector(".note-preview .note-file-card")).not.toBeNull();
    expect(paneOf("Anna").querySelector(".note-preview")).toBeNull();
  });

  it("offers the text snippets as they are now in every pane", async () => {
    disk.snippets = [{ id: "1", key: "gr", text: "Grüße" }];
    await pair();
    const write = async (name: string) => {
      const view = viewIn(paneOf(name));
      act(() => {
        view.focus();
        view.dispatch({ selection: { anchor: view.state.doc.length } });
      });
      for (const char of ";gr") {
        const at = view.state.selection.main.head;
        act(() => {
          view.dispatch({
            changes: { from: at, insert: char },
            selection: { anchor: at + 1 },
            userEvent: "input.type",
          });
        });
      }
      await pass(200);
      await key({ key: "Tab" }, view.contentDOM);
    };
    await write("Berg");
    disk.snippets = [{ id: "1", key: "gr", text: "Viele Grüße" }];
    await write("Anna");
    await pass(1000);
    expect(textOf("Berg")).toBe("Berg\nGrüße");
    expect(textOf("Anna")).toBe("Anna\nViele Grüße");
  });

  it("puts away the note of the other pane with its text, and leaves the one in use", async () => {
    await pair();
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    await inRowMenu("Anna", t("snooze.menu"));
    await press(one(".snooze-choice", document));
    await pass(100);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(disk.files.get("Anna")?.snooze).not.toBeNull();
    expect(panes().map(nameIn)).toEqual([null, "Berg"]);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nzwei");
    expect(activeLabel()).toBe("Berg, rechts");
    await undo();
    expect(disk.files.get("Anna")?.snooze).toBeNull();
    expect(panes().map(nameIn)).toEqual([null, "Berg"]);
    await type(paneOf("Berg"), " drei");
    await pass(1000);
    expect(textOf("Berg")).toBe("Berg\nzwei drei");
    expect(warning()).toBe("");
  });

  it("archives the note of the other pane, and undo gives back the day it was put away until", async () => {
    const until = "2000-01-01";
    disk.files.set("Anna", { title: "Anna", text: "Anna\n", version: 1, snooze: { until } });
    await pair();
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    await inRowMenu("Anna", t("archive.move"));
    expect(disk.files.get("Anna")).toMatchObject({ archived: true, text: "Anna\neins" });
    expect(panes().map(nameIn)).toEqual([null, "Berg"]);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nzwei");
    await undo();
    expect(disk.files.get("Anna")).toMatchObject({ archived: false, snooze: { until } });
  });

  it("changes nothing when a note to be put away cannot be saved", async () => {
    await pair();
    disk.broken = true;
    await type(paneOf("Anna"), "eins");
    await inRowMenu("Anna", t("snooze.menu"));
    await press(one(".snooze-choice", document));
    await pass(100);
    expect(disk.files.get("Anna")?.snooze ?? null).toBeNull();
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
  });

  it.each(["archive", "later", "desktop"] as const)(
    "says again why a note changed outside stays where it is (%s)",
    async (step) => {
      await pair();
      await type(paneOf("Anna"), "eins");
      changeOutside("Anna", "außen");
      await pass(2000);
      const told = () => container.querySelector(".notice-slot")?.textContent ?? "";
      expect(told()).toContain(t("error.changed"));
      await press(one(`.notice-slot [aria-label="${t("notes.dismiss")}"]`));
      expect(told()).toBe("");
      if (step === "desktop") await press(one(".hangar-desktop", paneOf("Anna")));
      else await inRowMenu("Anna", t(step === "archive" ? "archive.move" : "snooze.menu"));
      if (step === "later") await press(one(".snooze-choice", document));
      await pass(100);
      expect(told()).toContain(t("error.changed"));
      expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
      expect(textOf("Anna")).toBe("Anna\naußen");
    },
  );

  it("saves and closes both notes that the clean-up takes", async () => {
    await pair();
    await open("Anna");
    await beside("Chor");
    // Three notes are open; two of them go.
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    await type(paneOf("Chor"), "drei");
    await press(one(".nav-head .menu-button"));
    await pass(40);
    const entry = async (label: string) => {
      const found = [...container.querySelectorAll<HTMLElement>(".menu-panel button")].find(
        (each) => each.querySelector(".menu-label")?.textContent === label,
      );
      if (found === undefined) return false;
      await press(found);
      await pass(40);
      return true;
    };
    if (!(await entry(t("cleanup.menu")))) {
      await entry(t("menu.file"));
      await entry(t("cleanup.menu"));
    }
    await pass(100);
    for (const name of ["Anna", "Berg"]) {
      await press(one(`[aria-label="${t("cleanup.select", { title: name })}"]`));
    }
    await press(one(".cleanup-actions .primary-button"));
    await pass(200);
    expect([...disk.trashed].sort()).toEqual(["Anna\neins", "Berg\nzwei"]);
    await press(one(`[aria-label="${t("notes.back")}"]`));
    await pass(1000);
    expect(panes().map(nameIn).filter(Boolean)).toEqual(["Chor"]);
    expect(textIn(paneOf("Chor"))).toBe("Chor\ndrei");
    expect([...disk.files.keys()]).not.toContain("Anna");
    expect(warning()).toBe("");
  });

  it("keeps what the inbox appends to the note of the other pane, below what is typed there", async () => {
    await pair();
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    appendOutside("Anna", "aus dem Eingang");
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neins\n\naus dem Eingang\n");
    expect(textIn(paneOf("Anna"))).toBe(textOf("Anna"));
    expect(textIn(paneOf("Berg"))).toBe("Berg\nzwei");
    expect(warning()).toBe("");
    expect(container.querySelector(".notice-slot [role='alert']")).toBeNull();
    // Nothing typed there: the new line simply shows.
    appendOutside("Berg", "noch eine");
    await pass(1000);
    expect(textIn(paneOf("Berg"))).toBe("Berg\nzwei\n\nnoch eine\n");
    expect(activeLabel()).toBe("Berg, rechts");
  });

  it("searches in the note in use only", async () => {
    await pair();
    await type(paneOf("Berg"), "zwei");
    await key({ key: "f", code: "KeyF", ctrlKey: true }, viewIn(paneOf("Berg")).contentDOM);
    expect(paneOf("Berg").querySelector(".cm-panel")).not.toBeNull();
    expect(paneOf("Anna").querySelector(".cm-panel")).toBeNull();
  });

  it("shows only the note in use in the focus mode, and all of them again after it", async () => {
    await pair();
    await type(paneOf("Berg"), "zwei");
    await key({ key: "F11" });
    expect(paneOf("Anna").classList.contains("behind")).toBe(true);
    expect(paneOf("Berg").classList.contains("behind")).toBe(false);
    expect(container.querySelector(".pane-splitter")).toBeNull();
    // The other one is still reached.
    await key({ key: "F6" });
    expect(paneOf("Anna").classList.contains("behind")).toBe(false);
    expect(paneOf("Berg").classList.contains("behind")).toBe(true);
    await key({ key: "F11" });
    expect(container.querySelector(".behind")).toBeNull();
    expect(container.querySelector(".pane-splitter")).not.toBeNull();
    expect(textIn(paneOf("Berg"))).toBe("Berg\nzwei");
    expect(layout()).toBe("pair");
  });

  it("opens the note of the day in the pane in use", async () => {
    await pair();
    await type(paneOf("Anna"), "eins");
    await press(one(`[aria-label="${t("tray.today")}"], [title="${t("tray.today")}"]`));
    await pass(100);
    expect(panes().map(nameIn)).toEqual([null, "Berg"]);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(textIn(paneOf("Berg"))).toBe("Berg\n");
  });
});

describe("notes side by side: the task board of one pane (ADR 0077)", () => {
  /** Anna as board on the left, Berg as text on the right and in use. */
  async function boardAndText(): Promise<void> {
    disk.files.set("Anna", { title: "Anna", text: "- [ ] Milch\n", version: 1 });
    await start();
    await open("Anna");
    await toggleBoard();
    await beside("Berg");
    await pass(50);
  }

  it("shows beside the text of another note, each with its own words", async () => {
    await start();
    await open("Anna");
    await pass(50);
    await beside("Berg");
    await pass(50);
    await toggleBoard();
    expect(boardIn(paneOf("Berg"))).not.toBeNull();
    expect(boardIn(paneOf("Anna"))).toBeNull();
    await typeCard(paneOf("Berg"), "Brot");
    await type(paneOf("Anna"), "eins");
    await pass(1000);
    expect(textOf("Berg")).toBe("Berg\n\n- [ ] Brot\n");
    expect(textOf("Anna")).toBe("Anna\neins");
    // Back to the text in one pane leaves the other one alone.
    await open("Berg");
    await toggleBoard();
    expect(boardIn(paneOf("Berg"))).toBeNull();
    expect(textIn(paneOf("Berg"))).toBe("Berg\n\n- [ ] Brot\n");
  });

  it("follows what is done to its note from outside, not to the other one", async () => {
    await boardAndText();
    changeOutside("Anna", "- [ ] Brot\n");
    changeOutside("Berg", "- [ ] Käse\n");
    await pass(100);
    expect(boardIn(paneOf("Anna"))?.querySelectorAll(".board-card")).toHaveLength(2);
    expect(boardIn(paneOf("Anna"))?.textContent).not.toContain("Käse");
  });

  // Each of them by a key or a menu, which moves no focus out of the field by itself.
  it.each([
    ["the other pane comes into use", () => open("Berg")],
    ["another note is opened", () => open("Chor")],
    ["the pane is closed", () => closeOf(paneOf("Anna"))],
    ["another layout is chosen", () => choose("single", 0)],
    ["the window goes narrow", () => resize(NARROW)],
    ["the focus mode comes", () => key({ key: "F11" })],
    ["the app quits", quit],
    ["the text is shown again", toggleBoard],
    ["the note goes onto the desktop", () => press(one(".hangar-desktop", paneOf("Anna")))],
  ])("keeps a typed card in its own note when %s", async (_, leave) => {
    await boardAndText();
    await open("Anna");
    await typeCard(paneOf("Anna"), "Brot");
    await leave();
    await quit();
    await pass(1000);
    expect(textOf("Anna")).toBe("- [ ] Milch\n- [ ] Brot\n");
    expect(textOf("Berg")).toBe("Berg\n");
    expect(textOf("Chor")).toBe("Chor\n");
    expect(disk.flushed.at(-1)).toBe(true);
    expect(warning()).toBe("");
  });

  it.each(["archive", "snooze", "delete"] as const)(
    "takes a typed card along with its note (%s)",
    async (step) => {
      await boardAndText();
      await typeCard(paneOf("Anna"), "Brot");
      act(() => {
        rowOf("Anna").dispatchEvent(
          new MouseEvent("contextmenu", { bubbles: true, cancelable: true }),
        );
      });
      const label = {
        archive: "archive.move",
        snooze: "snooze.menu",
        delete: "notes.delete",
      } as const;
      const item = [...document.querySelectorAll<HTMLElement>(".popup-menu button")].find((each) =>
        each.textContent.includes(t(label[step])),
      );
      await press(item ?? container);
      if (step === "snooze") await press(one(".snooze-choice", document));
      await pass(1000);
      const words = "- [ ] Milch\n- [ ] Brot\n";
      if (step === "delete") expect(disk.trashed).toEqual([words]);
      else expect(textOf("Anna")).toBe(words);
      expect(panes().map(nameIn)).toEqual([null, "Berg"]);
      expect(textOf("Berg")).toBe("Berg\n");
    },
  );

  it("keeps a typed card when the note goes onto the desktop by another way", async () => {
    await boardAndText();
    await typeCard(paneOf("Anna"), "Brot");
    // From the tray or a set of the desk: this page only hears that something changed.
    Object.assign(disk.files.get("Anna") ?? {}, { onDesktop: true });
    fire("notes-changed");
    await pass(1000);
    // The page may not write the note now: the words stay in its text here, and it says so.
    expect(textOf("Anna")).toBe("- [ ] Milch\n");
    expect(textIn(paneOf("Anna"))).toBe("- [ ] Milch\n- [ ] Brot\n");
    expect(container.querySelector(".notice-slot")?.textContent).toContain(t("error.onDesktop"));
    Object.assign(disk.files.get("Anna") ?? {}, { onDesktop: false });
    fire("notes-changed");
    await quit();
    await pass(1000);
    expect(textOf("Anna")).toBe("- [ ] Milch\n- [ ] Brot\n");
    expect(textOf("Berg")).toBe("Berg\n");
    expect(disk.flushed.at(-1)).toBe(true);
  });

  it("keeps a typed card when the note changes outside and goes onto the desktop", async () => {
    await boardAndText();
    await typeCard(paneOf("Anna"), "Brot");
    changeOutside("Anna", "- [ ] Tee\n");
    Object.assign(disk.files.get("Anna") ?? {}, { onDesktop: true });
    await pass(1000);
    expect(textOf("Anna")).toBe("- [ ] Milch\n- [ ] Tee\n");
    expect(textIn(paneOf("Anna"))).toContain("- [ ] Brot\n");
    expect(paneOf("Anna").querySelector(".note-unsaved")).not.toBeNull();
  });

  it.each([
    [
      "hears that something changed",
      () => {
        fire("notes-changed");
        return pass(0);
      },
    ],
    ["opens the note once more", () => press(rowOf("Anna"))],
  ])("keeps a card typed while the note is read from the desktop: it %s", async (_, reads) => {
    await boardAndText();
    Object.assign(disk.files.get("Anna") ?? {}, { onDesktop: true });
    disk.slow = (command) => (command === "read_note" ? 800 : 0);
    await reads();
    await pass(100);
    // The board still shows; the read that takes it away is on its way.
    await typeCard(paneOf("Anna"), "Brot");
    await pass(3000);
    expect(textIn(paneOf("Anna"))).toBe("- [ ] Milch\n- [ ] Brot\n");
    expect(container.querySelector(".notice-slot")?.textContent).toContain(t("error.onDesktop"));
    Object.assign(disk.files.get("Anna") ?? {}, { onDesktop: false });
    await quit();
    await pass(1000);
    expect(textOf("Anna")).toBe("- [ ] Milch\n- [ ] Brot\n");
  });

  it("keeps a typed card when its note, on the desktop unheard, is opened once more", async () => {
    await boardAndText();
    await typeCard(paneOf("Anna"), "Brot");
    Object.assign(disk.files.get("Anna") ?? {}, { onDesktop: true });
    await open("Anna");
    await pass(1000);
    expect(textIn(paneOf("Anna"))).toBe("- [ ] Milch\n- [ ] Brot\n");
    expect(container.querySelector(".notice-slot")?.textContent).toContain(t("error.onDesktop"));
  });

  it("leaves the focus with the note in use, also after a restart", async () => {
    await boardAndText();
    await restart();
    await pass(100);
    expect(activeLabel()).toBe("Berg, rechts");
    expect(boardIn(paneOf("Anna"))?.contains(document.activeElement) ?? false).toBe(false);
    expect(boardIn(paneOf("Berg"))).toBeNull();
  });
});

describe("notes side by side: splitting, merging, suggested links and callouts", () => {
  async function pair(): Promise<void> {
    await start();
    await open("Anna");
    await pass(50);
    await beside("Berg");
    await pass(50);
  }
  const notice = async (label: string) => {
    const found = [...container.querySelectorAll<HTMLElement>(".notice-slot button")].find(
      (each) => each.textContent === label,
    );
    if (found === undefined) throw new Error(`no button ${label}`);
    await press(found);
    await pass(200);
  };
  const says = () => container.querySelector(".notice-slot")?.textContent ?? "";
  /** An entry of the menu of the note in use. */
  async function inNoteMenu(label: string): Promise<void> {
    await press(one(`[aria-label="${t("notes.more")}"]`, active()));
    const found = [...document.querySelectorAll<HTMLElement>(".popup-menu button")].find((each) =>
      each.textContent.includes(label),
    );
    if (found === undefined) throw new Error(`no entry ${label}`);
    await press(found);
    await pass(200);
  }
  const mark = (pane: HTMLElement, from: number, to: number) => {
    const view = viewIn(pane);
    act(() => {
      view.focus();
      view.dispatch({ selection: { anchor: from, head: to } });
    });
  };
  /** Merges notes chosen in the list. */
  async function merge(names: readonly string[]): Promise<void> {
    for (const name of names) await press(rowOf(name), { ctrlKey: true });
    await press(one(`[aria-label="${t("restructure.mergeItem")}"]`));
    await press(one(".merge-dialog button[type=submit]", document));
    await pass(300);
  }

  it("moves a part out of the note in use and saves the other one first", async () => {
    disk.files.set("Berg", { title: "Berg", text: "Berg\n\nTeil eins\n", version: 1 });
    await pair();
    await type(paneOf("Anna"), "eins");
    mark(paneOf("Berg"), 6, 15);
    await inNoteMenu(t("restructure.splitItem"));
    expect(textOf("Teil")).toContain("Teil eins");
    expect(textOf("Berg")).toContain("[[Teil]]");
    expect(textIn(paneOf("Berg"))).toBe(textOf("Berg"));
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
    // Both take text again.
    for (const pane of panes()) expect(viewIn(pane).state.readOnly).toBe(false);
    await type(paneOf("Anna"), " zwei");
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neins zwei");
  });

  it("closes the part again in whatever pane it is open once that is undone", async () => {
    disk.files.set("Berg", { title: "Berg", text: "Berg\n\nTeil eins\n", version: 1 });
    await pair();
    mark(paneOf("Berg"), 6, 15);
    await inNoteMenu(t("restructure.splitItem"));
    const label = t("notes.undo");
    fire("notes-changed");
    await pass(100);
    await beside("Teil");
    expect(panes().map(nameIn)).toContain("Teil");
    await notice(label);
    expect(panes().map(nameIn)).not.toContain("Teil");
    expect(textIn(paneOf("Berg"))).toBe("Berg\n\nTeil eins\n");
    expect(textIn(paneOf("Anna"))).toBe("Anna\n");
  });

  it("merges both open notes with their text, and undo leaves none of the made ones open", async () => {
    await pair();
    await type(paneOf("Anna"), "eins\n");
    await type(paneOf("Berg"), "zwei\n");
    await merge(["Anna", "Berg"]);
    expect(textOf("Alles")).toBe("Anna\neins\nBerg\nzwei\n");
    // It opens where the command came from; the notes in the trash are in no pane.
    expect(panes().map(nameIn)).toEqual([null, "Alles"]);
    await notice(t("notes.undo"));
    expect(says()).toContain(t("restructure.undone"));
    expect(panes().map(nameIn)).toEqual([null, null]);
    expect(textOf("Anna")).toBe("Anna\neins\n");
    expect(textOf("Berg")).toBe("Berg\nzwei\n");
    await pass(2000);
    expect([...disk.files.keys()]).not.toContain("Alles");
    expect(warning()).toBe("");
  });

  it("merges nothing while one of the notes cannot be saved", async () => {
    await pair();
    disk.broken = true;
    await type(paneOf("Anna"), "eins");
    await merge(["Anna", "Berg"]);
    expect([...disk.files.keys()]).not.toContain("Alles");
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
    // And the text can still be typed on.
    await type(paneOf("Anna"), " zwei");
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins zwei");
  });

  it("leaves every note open with its text when merging is refused", async () => {
    await pair();
    await type(paneOf("Anna"), "eins");
    await type(paneOf("Berg"), "zwei");
    disk.mergeRefused = "leaves-files";
    await merge(["Anna", "Berg"]);
    expect(panes().map(nameIn)).toEqual(["Anna", "Berg"]);
    expect(textIn(paneOf("Anna"))).toBe("Anna\neins");
    // Both take text again.
    await type(paneOf("Berg"), " drei");
    await pass(1000);
    expect(textOf("Berg")).toBe("Berg\nzwei drei");
    expect(textOf("Anna")).toBe("Anna\neins");
  });

  it("takes a card still being typed along into the merged note", async () => {
    await pair();
    await toggleBoard();
    await typeCard(paneOf("Berg"), "Brot");
    await merge(["Anna", "Berg"]);
    expect(textOf("Alles")).toBe("Anna\nBerg\n\n- [ ] Brot\n");
    expect(panes().map(nameIn)).toEqual([null, "Alles"]);
    expect(warning()).toBe("");
  });

  const hintsIn = (name: string) =>
    [...paneOf(name).querySelectorAll(".cm-link-hint")].map((each) => each.textContent);

  it("offers links in every pane, never to its own note, and none a person said no to", async () => {
    disk.linkHints = true;
    disk.files.set("Anna", { title: "Anna", text: "Anna\nAnna singt im Chor\n", version: 1 });
    disk.files.set("Berg", { title: "Berg", text: "Berg\nAnna am Berg, Chor\n", version: 1 });
    await pair();
    await pass(500);
    expect(hintsIn("Anna")).toEqual(["Chor"]);
    expect(hintsIn("Berg")).toEqual(["Anna", "Chor"]);
    // Alt+Enter links in the note in use, Alt+Shift+Enter asks.
    mark(paneOf("Berg"), 7, 7);
    await key({ key: "Enter", altKey: true }, viewIn(paneOf("Berg")).contentDOM);
    expect(textIn(paneOf("Berg"))).toBe("Berg\n[[Anna]] am Berg, Chor\n");
    expect(textIn(paneOf("Anna"))).toBe("Anna\nAnna singt im Chor\n");
    mark(paneOf("Anna"), 21, 21);
    await key({ key: "Enter", altKey: true, shiftKey: true }, viewIn(paneOf("Anna")).contentDOM);
    const no = [...document.querySelectorAll<HTMLElement>(".cm-link-box button")].at(-1);
    await press(no ?? container);
    expect(disk.ignored).toEqual(["Chor"]);
    await draw();
    await pass(200);
    expect(hintsIn("Anna")).toEqual([]);
    expect(hintsIn("Berg")).toEqual([]);
  });

  it("puts a callout into the note in use", async () => {
    await pair();
    mark(paneOf("Berg"), 5, 5);
    await key({ key: "p", code: "KeyP", ctrlKey: true, shiftKey: true });
    const label = t("callout.insert.tip");
    const input = one(".command-field input", document);
    if (!(input instanceof HTMLInputElement)) throw new Error("no field");
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(input, label);
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await pass(50);
    await key({ key: "Enter" }, input);
    await pass(1000);
    expect(textOf("Berg")).toContain("[!");
    expect(textOf("Anna")).toBe("Anna\n");
  });
});

describe("notes side by side: the symbol of each note (ADR 0079)", () => {
  const signIn = (name: string) =>
    paneOf(name).querySelector(".note-title .note-symbol")?.getAttribute("aria-label") ?? null;
  async function pair(): Promise<void> {
    await start();
    await open("Anna");
    await pass(50);
    await beside("Berg");
    // Its text has the focus now.
    await pass(50);
  }
  /** Opens the symbols from the menu of a row and takes one. */
  async function pick(name: string, symbol: string): Promise<void> {
    act(() => {
      rowOf(name).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    });
    await pass(0);
    const entry = [...document.querySelectorAll<HTMLElement>(".popup-menu button")].find((each) =>
      each.textContent.includes(t("symbol.menu")),
    );
    await press(entry ?? container);
    await press(one(`.popup-menu [data-symbol="${symbol}"]`, document));
    await pass(50);
  }

  it("shows in the pane that has the note, whichever is in use", async () => {
    await pair();
    await type(paneOf("Anna"), "eins");
    await press(one(".note-title", paneOf("Anna")));
    await pick("Berg", "star");
    expect(signIn("Berg")).toBe(t("symbol.star"));
    expect(signIn("Anna")).toBeNull();
    await pick("Anna", "home");
    expect(signIn("Anna")).toBe(t("symbol.home"));
    expect(signIn("Berg")).toBe(t("symbol.star"));
    await pass(1000);
    expect(textOf("Anna")).toBe("Anna\neins");
    expect(textOf("Berg")).toBe("Berg\n");
  });

  it("gives the symbol found by its name to the note in use", async () => {
    await pair();
    await key({ key: "p", code: "KeyP", ctrlKey: true, shiftKey: true });
    const input = one(".command-field input", document);
    if (!(input instanceof HTMLInputElement)) throw new Error("no field");
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(
        input,
        t("palette.symbol", { name: t("symbol.star") }),
      );
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await pass(50);
    await key({ key: "Enter" }, input);
    await pass(1000);
    expect(disk.files.get("Berg")?.symbol).toBe("star");
    expect(disk.files.get("Anna")?.symbol).toBeUndefined();
    expect(signIn("Berg")).toBe(t("symbol.star"));
    expect(signIn("Anna")).toBeNull();
  });
});
