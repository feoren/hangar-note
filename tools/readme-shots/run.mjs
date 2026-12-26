// Renders the README screenshots into docs/images from the real frontend with a mocked backend
// (mock.ts) in a headless Chromium based browser: one image per scene and color scheme, e.g.
// hangar-note-dark.png (the overview) and hangar-note-sticky-light.png. Modeled on Hangar's
// tools/readme-shots (MIT, same owner).
//
// Usage: pnpm readme:shots [--scene <name>]... [--build <number>] [--look hangar|paper]
//                          [--width <px>] [--lang <code>] [--out <dir>]
//   --scene  only these scenes (default: every scene of the README and the user guide; the check
//            scenes, such as drive, settings and projects, run only when named and only with --out)
//   --build  the build number the images show (X.Y.Z-B). Default: the commits of HEAD plus one,
//            the number of the release built right after the commit with these images. Each image
//            carries the version in a text chunk, which tools/release.py compares before a build.
//   --look   every chosen scene in this look instead of its own
//   --width  the window's width in px, 760 to 2560 (default 1296; the height stays). Below 760
//            the sidebar opens over the notes and is folded at the start (src/looks.ts
//            NAV_MIN_WIDTH), so no scene can start there.
//   --lang   the app's language, one of the twelve (default en); the scenes that wait for an
//            English text (overview, drive, project-hidden) need en; settings, sticky, search,
//            see-through, rolled-up, rolled-up-paper, project-sticky and the import scenes run in
//            every language
//   --out    a folder under tests/.tmp for the images instead of docs/images, for a look at a
//            change without touching the README's images; never inside tests/.tmp/readme-shots,
//            which is removed at the end. The names get the look, width and language.
//   --look, --width and --lang only together with --out.
//
// Starts its own Vite server on a free port, never touches a running Hangar Note, and keeps all
// temporary files (browser profile, Vite cache) under tests/.tmp/readme-shots, which it removes at
// the end. A scene that gets stuck leaves the page as it stood in
// tests/.tmp/readme-shots-failed-<scene>.png.
import react from "@vitejs/plugin-react";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer as createNetServer } from "node:net";
import path from "node:path";
import { createServer } from "vite";

import { findBrowser, launchBrowser, sleep, waitFor } from "./browser.mjs";
import { optimizePng, pngSize, stampVersion } from "./png.mjs";

const HERE = import.meta.dirname;
const REPO = path.resolve(HERE, "../..");
const WORK = path.join(REPO, "tests/.tmp/readme-shots");
const DOCS_IMAGES = path.join(REPO, "docs/images");
const CHECK_ROOT = path.join(REPO, "tests/.tmp");

const README_WIDTH = 1296;
/** The narrowest window with the sidebar beside the notes (src/looks.ts NAV_MIN_WIDTH). */
const MIN_WIDTH = 760;
const MAX_WIDTH = 2560;
/** The app's languages (src/i18n.ts LANGUAGES). */
const LANGUAGES = ["de", "en", "el", "es", "fr", "it", "ja", "pl", "pt", "ru", "tr", "zh"];
/** The window's width; `--width` changes it for a check (main). */
let WIDTH = README_WIDTH;
const HEIGHT = 839;
const KB = 1024;
const SCHEMES = ["dark", "light"];
const TITLE = "README-SHOTS-HARNESS";
/** The sticky notes' choice of line numbers (src/lineNumbersChoice.ts). */
const LINE_NUMBERS_KEY = "hangar-note.sticky.lineNumbers";

/**
 * The document the app runs in: the page itself, or the sticky note's frame in sticky.html. Every
 * expression below reads the app through it.
 */
const DOC = `(document.querySelector("iframe")?.contentDocument ?? document)`;

/** Clicks the first element matching `selector` whose text contains `text` (if given). */
const click = (selector, text = null) => `(() => {
  const all = [...${DOC}.querySelectorAll(${JSON.stringify(selector)})];
  const target = all.find((el) => ${JSON.stringify(text)} === null || el.textContent.includes(${JSON.stringify(text)}));
  if (!target) throw new Error("Nothing to click: " + ${JSON.stringify(`${selector} ${text ?? ""}`)});
  target.click();
  return true;
})()`;

/**
 * Ctrl+clicks (or Shift+clicks with `shift`) the first element matching `selector` whose text
 * contains `text`: the multi-selection's click (ADR 0033), which `element.click()` cannot send.
 */
const modClick = (selector, text, shift = false) => `(() => {
  const all = [...${DOC}.querySelectorAll(${JSON.stringify(selector)})];
  const target = all.find((el) => el.textContent.includes(${JSON.stringify(text)}));
  if (!target) throw new Error("Nothing to click: " + ${JSON.stringify(`${selector} ${text}`)});
  const view = target.ownerDocument.defaultView;
  target.dispatchEvent(new view.MouseEvent("click", {
    bubbles: true, cancelable: true, button: 0, ctrlKey: ${!shift}, shiftKey: ${shift},
  }));
  return true;
})()`;

/** True once an element matching `selector` exists whose text contains `text` (if given). */
const shows = (selector, text = null) => `(() => {
  const all = [...${DOC}.querySelectorAll(${JSON.stringify(selector)})];
  return all.some((el) => ${JSON.stringify(text)} === null || el.textContent.includes(${JSON.stringify(text)}));
})()`;

/** True once at least `count` elements match `selector`. */
const count = (selector, at) =>
  `(${DOC}.querySelectorAll(${JSON.stringify(selector)}).length >= ${at})`;

/** Takes the focus away from where a click left it, so no focus ring shows. */
const BLUR = `(() => {
  const active = ${DOC}.activeElement;
  if (active instanceof HTMLElement || active?.blur) active.blur();
  return true;
})()`;

/** Opens the note titled `title` from the list and waits for its text in the editor. */
const openNote = (title) => [
  {
    run: click(".note-row, .card-open", title),
    // The Paper look has no title of its own above the text: there the editor is waited for.
    ready: `(${DOC}.querySelector(".hangar-title") ? ${shows(".hangar-title", title)} : ${shows(".note-body .cm-content", title)})`,
  },
  { ready: shows(".note-body .cm-content", title) },
  { run: BLUR, ready: "true" },
];

/** Pastes a picture at the end of the open text, as Ctrl+V would (ADR 0038). */
const PASTE_IMAGE = `(() => {
  const content = ${DOC}.querySelector(".cm-content");
  const win = content.ownerDocument.defaultView;
  content.focus();
  content.dispatchEvent(new win.KeyboardEvent("keydown", { key: "End", code: "End", keyCode: 35, ctrlKey: true, bubbles: true, cancelable: true }));
  const canvas = document.createElement("canvas");
  canvas.width = 240;
  canvas.height = 120;
  const draw = canvas.getContext("2d");
  draw.fillStyle = "#d9793f";
  draw.fillRect(0, 0, 240, 120);
  const bytes = Uint8Array.from(atob(canvas.toDataURL("image/png").split(",")[1]), (each) => each.charCodeAt(0));
  const data = new win.DataTransfer();
  data.items.add(new win.File([bytes], "image.png", { type: "image/png" }));
  content.dispatchEvent(new win.ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  return true;
})()`;

/** The main window is up: the sidebar with the version, and the first list of notes. */
const HUB_BOOT = `(() => {
  const doc = ${DOC};
  return (
    doc.querySelector(".nav .brand-version") !== null &&
    doc.querySelectorAll(".note-row, .paper-card, .card").length > 0
  );
})()`;

/** The quick search window is up with the notes changed last (ADR 0017). */
const SEARCH_BOOT = `(() => {
  const doc = ${DOC};
  return doc.querySelectorAll(".quick-search-row").length >= 3;
})()`;

/** The sticky note is up with its text. */
const STICKY_BOOT = `(() => {
  const doc = ${DOC};
  return doc.querySelector(".note .cm-content")?.textContent.includes("Trip to the coast") === true;
})()`;

/** atlas-web's sticky note of the project scenes (ADR 0028) is up, with its text. */
const PROJECT_STICKY_BOOT = `(() => {
  const doc = ${DOC};
  return doc.querySelector(".note .cm-content")?.textContent.includes("Deploy steps") === true;
})()`;

/** A shared note on the desktop is up: its text, or the line that stands for it. */
const SHARED_STICKY_BOOT = `(() => {
  const doc = ${DOC};
  return doc.querySelector(".shared-sticky .cm-content") !== null ||
    doc.querySelector(".shared-sticky-line") !== null;
})()`;

/**
 * The language a run asks for (`--lang`), read before the scenes are built: the import scenes
 * click and wait for texts in it, so they run in every language. `main` checks the option again.
 */
const SCENE_LANG = (() => {
  const args = process.argv.slice(2);
  const at = args.findIndex((arg) => arg === "--lang" || arg.startsWith("--lang="));
  if (at < 0) return "en";
  const value = args[at].startsWith("--lang=") ? args[at].slice("--lang=".length) : args[at + 1];
  return LANGUAGES.includes(value) ? value : "en";
})();
const SCENE_TEXTS = JSON.parse(readFileSync(path.join(REPO, "i18n", `${SCENE_LANG}.json`), "utf8"));

/** A UI text in the run's language with its `{name}` places filled in (src/i18n.ts does the same). */
const uiText = (key, values = {}) =>
  String(SCENE_TEXTS[key] ?? key).replace(/\{(\w+)\}/g, (place, name) =>
    name in values ? String(values[name]) : place,
  );

/**
 * The command search (ADR 0059) over an open note, opened with Ctrl+K; `type`: a UI text whose
 * first word is typed into it (the first of several separated by commas).
 */
function paletteScene({ name, look = "hangar", width, type }) {
  const typed = type === undefined ? null : uiText(type).split(",")[0];
  return {
    name,
    file: `hangar-note-${name}`,
    check: true,
    ...(width === undefined ? {} : { width, boot: count(".note-row, .card-open", 7) }),
    maxBytes: 300 * KB,
    look,
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...openNote("Release checklist"),
      {
        run: `(() => {
          const target = ${DOC}.querySelector(".note-editor .cm-content");
          target.focus();
          target.dispatchEvent(new KeyboardEvent("keydown", { key: "k", code: "KeyK", ctrlKey: true, bubbles: true, cancelable: true }));
          return true;
        })()`,
        ready: shows(".command-palette[open] .command-row"),
      },
      ...(typed === null
        ? []
        : [
            {
              run: `(() => {
                const field = ${DOC}.querySelector(".command-field input");
                const view = field.ownerDocument.defaultView;
                Object.getOwnPropertyDescriptor(view.HTMLInputElement.prototype, "value").set.call(field, ${JSON.stringify(typed)});
                field.dispatchEvent(new view.Event("input", { bubbles: true }));
                return true;
              })()`,
              ready: `${DOC}.querySelector(".command-field input").value === ${JSON.stringify(typed)}`,
            },
          ]),
    ],
  };
}

/**
 * The list's groups and saved searches (ADR 0061): `menu` opens the order's menu, `type` searches,
 * `save` then asks for the search's name.
 */
function listScene({ name, look = "hangar", width, menu = false, type, save = false }) {
  // In a narrower window the sidebar may be a closed drawer.
  const drawer = width !== undefined;
  const rows = count(".note-row, .card-open", 3);
  return {
    name,
    file: `hangar-note-${name}`,
    check: true,
    ...(width === undefined ? {} : { width, boot: count(".note-row", 7) }),
    maxBytes: 300 * KB,
    look,
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...(drawer ? [] : [{ ready: shows(".nav-item", "Open tasks") }]),
      ...(menu
        ? [{ run: click(".list-sort"), ready: count(".popup-menu [role='menuitemradio']", 2) }]
        : []),
      ...(type === undefined
        ? []
        : [
            {
              run: `(() => {
                const field = ${DOC}.querySelector(".search input");
                const view = field.ownerDocument.defaultView;
                field.focus();
                Object.getOwnPropertyDescriptor(view.HTMLInputElement.prototype, "value").set.call(field, ${JSON.stringify(type)});
                field.dispatchEvent(new view.Event("input", { bubbles: true }));
                return true;
              })()`,
              ready: `(${shows(".search-save", "")} && ${rows.replace("3", "1")})`,
            },
          ]),
      ...(save ? [{ run: click(".search-save"), ready: shows(".save-search") }] : []),
    ],
  };
}

/**
 * Text snippets, clean up and "show again later" (ADR 0072 to 0074): each view in both looks, wide
 * and at 420 px.
 */
function toolsScenes() {
  const rows = count(".note-row, .card-open", 4);
  const drawer = (narrow, ready) =>
    narrow
      ? [{ run: click(`button[aria-label="${uiText("nav.show")}"]`), ready: shows(ready) }]
      : [];
  const palette = (label, ready) => [
    {
      run: `(() => {
        ${DOC}.body.dispatchEvent(new KeyboardEvent("keydown", { key: "k", code: "KeyK", ctrlKey: true, bubbles: true, cancelable: true }));
        return true;
      })()`,
      ready: shows(".command-palette[open] .command-row"),
    },
    { run: click(".command-palette[open] .command-row", uiText(label)), ready },
  ];
  const views = {
    list: () => [{ ready: shows(".note-row-later") }],
    later: (narrow) => [
      ...drawer(narrow, '[data-focus-id="later"]'),
      { run: click('[data-focus-id="later"]'), ready: count(".later-row", 2) },
    ],
    dialog: () => [
      {
        run: `(() => {
          const row = ${DOC}.querySelector(".note-row, .card-open");
          const box = row.getBoundingClientRect();
          row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: box.left + 40, clientY: box.top + 10 }));
          return true;
        })()`,
        ready: shows(".popup-menu [role='menuitem']", uiText("snooze.menu")),
      },
      {
        run: click(".popup-menu [role='menuitem']", uiText("snooze.menu")),
        ready: shows(".snooze-dialog[open]"),
      },
    ],
    cleanup: () => [
      ...palette("cleanup.menu", count(".cleanup-row", 6)),
      {
        run: `(() => {
          const boxes = ${DOC}.querySelectorAll(".cleanup-row input");
          boxes[0].click();
          boxes[1].click();
          return true;
        })()`,
        ready: shows(".cleanup-actions"),
      },
    ],
    settings: () => [
      ...palette("snippets.manage", count(".snippet-row", 3)),
      {
        run: `(() => {
          ${DOC}.querySelector(".snippets").scrollIntoView({ block: "center" });
          return true;
        })()`,
        ready: "true",
      },
    ],
    compare: () => [
      ...palette("cleanup.menu", count(".cleanup-row", 6)),
      {
        run: `(() => {
          const details = ${DOC}.querySelector(".cleanup-compare");
          details.querySelector("summary").click();
          details.scrollIntoView({ block: "center" });
          return true;
        })()`,
        ready: shows(".cleanup-compare[open] pre"),
      },
    ],
    form: () => [
      ...palette("snippets.manage", count(".snippet-row", 3)),
      {
        run: `(() => {
          ${DOC}.querySelectorAll(".snippet-row button")[0].click();
          return true;
        })()`,
        ready: shows(".snippet-form"),
      },
      {
        run: `(() => {
          ${DOC}.querySelector(".snippet-form").scrollIntoView({ block: "center" });
          return true;
        })()`,
        ready: "true",
      },
    ],
    type: () => [
      ...openNote("Release checklist"),
      {
        run: `(() => {
          const content = ${DOC}.querySelector(".note-body .cm-content");
          content.focus();
          content.dispatchEvent(new KeyboardEvent("keydown", { key: "End", code: "End", keyCode: 35, ctrlKey: true, bubbles: true, cancelable: true }));
          ${DOC}.execCommand("insertParagraph");
          ${DOC}.execCommand("insertParagraph");
          ${DOC}.execCommand("insertText", false, ";g");
          return true;
        })()`,
        ready: count(".cm-tooltip-autocomplete li", 2),
      },
    ],
  };
  return Object.entries(views).flatMap(([view, steps]) =>
    ["hangar", "paper"].flatMap((look) =>
      [false, true].map((narrow) => {
        const name = `tools-${view}-${look}${narrow ? "-narrow" : ""}`;
        return {
          name,
          file: `hangar-note-${name}`,
          check: true,
          ...(narrow ? { width: 420, boot: rows } : {}),
          maxBytes: 600 * KB,
          look,
          steps: [{ ready: rows }, ...steps(narrow)],
        };
      }),
    ),
  );
}

/** The name of the scene of a view: its place "day" is the view "today". */
const viewName = (place) => (place === "day" ? "today" : place);

/** "Today" or the calendar (ADR 0062), in a window of `width` with the sidebar as a drawer. */
function dayScene({ name, place, look = "hangar", width }) {
  const open = {
    run: click(`[data-focus-id="${place}"]`),
    ready: place === "day" ? count(".day-note", 5) : count(".cal-task, .cal-dot", 6),
  };
  return {
    name,
    file: `hangar-note-${name}`,
    check: true,
    ...(width === undefined ? {} : { width, boot: count(".note-row, .card-open", 7) }),
    maxBytes: 400 * KB,
    look,
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...(width === undefined
        ? []
        : [
            {
              run: click(`button[aria-label="${uiText("nav.show")}"]`),
              ready: shows(`[data-focus-id="${place}"]`),
            },
          ]),
      open,
      { run: BLUR, ready: "true" },
    ],
  };
}

/**
 * "Ask your notes" (ADR 0070): the empty page, the passages before they are sent ("review"), the
 * answer, nothing found and Hangar gone. In a narrow window the sidebar is a drawer. `after` are more
 * steps at the end.
 */
function askScene(state, width, after = []) {
  const drawer = width !== undefined;
  const name = `ask-${state}${drawer ? `-${width}` : ""}`;
  const answer = {
    review: ".ask-card .ask-sources",
    many: ".ask-card .ask-sources",
    message: ".ask-card .ask-sources",
    answer: ".ask-others, .ask-turn > .ask-sources",
  };
  const ready = { ...answer, nothing: ".ask-card", error: ".ask-card button" }[state];
  return {
    name,
    file: `hangar-note-${name}`,
    check: true,
    ...(drawer ? { width, boot: count(".note-row, .card-open", 7) } : {}),
    maxBytes: 400 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...(drawer
        ? [
            {
              run: click(`button[aria-label="${uiText("nav.show")}"]`),
              ready: shows('[data-focus-id="ask"]'),
            },
          ]
        : []),
      { run: click('[data-focus-id="ask"]'), ready: shows(".ask-page .chat-model-name") },
      ...(state === "empty"
        ? []
        : [
            {
              run: `(() => {
                const input = ${DOC}.querySelector(".ask-page .chat-input");
                const win = input.ownerDocument.defaultView;
                const set = Object.getOwnPropertyDescriptor(win.HTMLTextAreaElement.prototype, "value").set;
                set.call(input, "What do we still have to do before the release?");
                input.dispatchEvent(new win.Event("input", { bubbles: true }));
                return true;
              })()`,
              ready: `(!${DOC}.querySelector(".ask-page .chat-send").disabled)`,
            },
            { run: click(".ask-page .chat-send"), ready: shows(ready) },
            ...(state === "message"
              ? [
                  {
                    run: click(".ask-actions .primary-button"),
                    ready: shows(".ask-actions .ask-problem"),
                  },
                ]
              : []),
          ]),
      ...after,
      { run: BLUR, ready: "true" },
    ],
  };
}

/**
 * File > "Import notes ..." (ADR 0029), up to the preview of the folder the mock "chose", or
 * File > "Import from Sticky Notes ..." (ADR 0031), up to the preview of the mock's notes.
 */
const importOpen = (item = "import.menu", notes = 42) => [
  {
    run: click(".nav-head .menu-button"),
    ready: shows(".menu-panel .menu-label", uiText("menu.file")),
  },
  {
    run: click(".menu-panel button", uiText("menu.file")),
    ready: shows(".menu-panel .menu-label", uiText(item)),
  },
  {
    run: click(".menu-panel button", uiText(item)),
    ready: shows(".import-dialog .import-lead", uiText("import.notes", { count: notes })),
  },
];

/** The app menu's Help open, up to its "Check for updates" (only in a build that updates itself). */
const helpOpen = () => [
  {
    run: click(".nav-head .menu-button"),
    ready: shows(".menu-panel .menu-label", uiText("menu.help")),
  },
  {
    run: click(".menu-panel button", uiText("menu.help")),
    ready: shows(".menu-panel .menu-label", uiText("update.check")),
  },
];

const chatToggle = (ready) => ({
  run: click(`button[aria-label="${uiText("chat.title")}"]`),
  ready,
});

/** Opens the chat of the open note (ADR 0050), its model known. */
const openChat = (model = "qwen3:8b") => [
  chatToggle(shows(".chat-input")),
  { ready: shows(".chat-model-name", model) },
];

/** The window with the models over the open chat. */
const openPicker = (model) => [
  ...openChat(model),
  { run: click(".chat-model"), ready: shows(".chat-picker .picker-row") },
];

const chatSendable = `(!${DOC}.querySelector(${JSON.stringify(`.chat-foot button[aria-label="${uiText("chat.send")}"]`)}).disabled)`;

/** Opens the chat of the open note and asks for two tasks. */
const askChat = (ready, model) => [
  ...openChat(model),
  {
    run: `(() => {
      const input = ${DOC}.querySelector(".chat-input");
      const win = input.ownerDocument.defaultView;
      const set = Object.getOwnPropertyDescriptor(win.HTMLTextAreaElement.prototype, "value").set;
      set.call(input, "Make tasks of the last points");
      input.dispatchEvent(new win.Event("input", { bubbles: true }));
      return true;
    })()`,
    ready: chatSendable,
  },
  { run: click(`.chat-foot button[aria-label="${uiText("chat.send")}"]`), ready },
];

/** Sticky note sizes the chat has to fit, from the smallest (bounds.rs). */
const CHAT_STICKY_SIZES = [
  [200, 160],
  [240, 260],
  [320, 320],
];

const resizeSticky = (width, height) => ({
  run: `(() => {
    const frame = document.querySelector(".window");
    frame.style.width = "${width}px";
    frame.style.height = "${height}px";
    return true;
  })()`,
  ready: `(${DOC}.documentElement.clientWidth === ${width})`,
});

/** Check scenes of the chat: its states, in the main window and in sticky notes. */
function chatScenes() {
  const states = {
    writing: () => askChat(shows(".cm-ai-added")),
    proposal: () => askChat(shows(".chat-decide")),
    lost: () => askChat(shows(".chat-decide")),
    consent: () => askChat(shows(".chat-consent"), "OpenAI: GPT Latest"),
    error: () => askChat(shows(".chat-turn .chat-status")),
    // Nothing asked yet; "none": no provider ready; "short": a Hangar without the full catalog.
    empty: () => openChat(),
    idea: () => [...openChat(), { run: click(".chat-idea"), ready: chatSendable }],
    none: () => [chatToggle(shows(".chat-waiting"))],
    thinking: () => askChat(shows(".chat-time")),
    menu: () => openPicker(),
    // The closed button: a model on the internet with a level, one on another computer.
    cloud: () => openChat("Claude Sonnet"),
    network: () => openChat("llama3.3:70b"),
    selection: () => [
      ...openChat("llama3.3:70b"),
      {
        run: `(() => {
          const doc = ${DOC};
          doc.querySelector(".cm-content").focus();
          const lines = doc.querySelectorAll(".cm-line");
          const range = doc.createRange();
          range.selectNodeContents([...lines].find((line) => line.textContent.length > 5));
          const picked = doc.defaultView.getSelection();
          picked.removeAllRanges();
          picked.addRange(range);
          return true;
        })()`,
        ready: shows(".chat-selection"),
      },
    ],
    short: () => openPicker("qwen3:8b"),
    levels: () => openPicker("Claude Sonnet"),
    standard: () => openPicker("Claude Opus"),
    many: () => [
      ...openPicker(),
      {
        run: click(".picker-all"),
        ready: count(".picker-row", 400),
      },
      {
        run: `(() => {
          const doc = ${DOC};
          const list = doc.querySelector(".picker-list");
          const box = list.scrollHeight > list.clientHeight ? list : list.parentElement;
          box.scrollTop = doc.querySelector(".picker-all").offsetTop - 60;
          return true;
        })()`,
        ready: "true",
      },
    ],
    search: () => [
      ...openPicker(),
      {
        run: `(() => {
          const input = ${DOC}.querySelector(".picker-search input");
          const win = input.ownerDocument.defaultView;
          Object.getOwnPropertyDescriptor(win.HTMLInputElement.prototype, "value").set.call(input, "cobalt 13");
          input.dispatchEvent(new win.Event("input", { bubbles: true }));
          return true;
        })()`,
        ready: shows(".picker-row", "Cobalt: Model 13"),
      },
    ],
    off: () => [
      { run: click(`button[aria-label="${uiText("chat.title")}"]`), ready: shows(".chat-box") },
    ],
  };
  return Object.entries(states).flatMap(([state, steps]) => [
    {
      name: `chat-${state}`,
      file: `hangar-note-chat-${state}`,
      maxBytes: 600 * KB,
      look: "hangar",
      check: true,
      steps: [
        { ready: count(".note-row, .card-open", 7) },
        ...openNote("Release checklist"),
        ...steps(),
      ],
    },
    {
      name: `chat-${state}-sticky`,
      file: `hangar-note-chat-${state}-sticky`,
      maxBytes: 600 * KB,
      page: "sticky.html",
      look: "hangar",
      boot: STICKY_BOOT,
      check: true,
      steps: steps(),
    },
    ...CHAT_STICKY_SIZES.map(([width, height]) => ({
      name: `chat-${state}-sticky-${width}`,
      file: `hangar-note-chat-${state}-sticky-${width}x${height}`,
      maxBytes: 600 * KB,
      page: "sticky.html",
      look: "hangar",
      boot: STICKY_BOOT,
      check: true,
      steps: [resizeSticky(width, height), ...steps()],
    })),
  ]);
}

/**
 * Check scenes of the search in a note (editorFind.ts): opened with its key, words typed, `next`
 * times on; `replace` opens the second row too.
 */
// The search in a note: its fields, and the steps that open and fill them.
const findField = (index) => `${DOC}.querySelectorAll(".cm-find input")[${index}]`;
const fillFind = (index, text) => ({
  run: `(() => {
    const field = ${findField(index)};
    field.focus();
    field.value = ${JSON.stringify(text)};
    field.dispatchEvent(new field.ownerDocument.defaultView.Event("input", { bubbles: true }));
    return true;
  })()`,
  ready: `(${findField(index)}.value === ${JSON.stringify(text)})`,
});
const searchNote = (words, { replace = null, next = 0 } = {}) => [
  {
    run: `(() => {
      const content = ${DOC}.querySelector(".cm-content");
      const win = content.ownerDocument.defaultView;
      content.focus();
      const init = { bubbles: true, cancelable: true, ctrlKey: true };
      content.dispatchEvent(new win.KeyboardEvent("keydown", ${
        replace === null
          ? '{ key: "f", code: "KeyF", ...init }'
          : '{ key: "h", code: "KeyH", ...init }'
      }));
      return true;
    })()`,
    ready: shows(".cm-find"),
  },
  ...(replace === null ? [] : [fillFind(1, replace)]),
  fillFind(0, words),
  ...Array(next).fill({
    run: click(`.cm-find button[aria-label="${uiText("find.next")}"]`),
    ready: "true",
  }),
];

function findScenes() {
  // Pasted after the text; the last line alone holds the words, far below what is in sight.
  const long = {
    run: `(() => {
      const content = ${DOC}.querySelector(".cm-content");
      const win = content.ownerDocument.defaultView;
      content.focus();
      const data = new win.DataTransfer();
      data.setData("text/plain", "A line of a very long note, nothing to see.\\n".repeat(23000) + "The **needle** at last.\\n\\nEnd".padEnd(400, "\\n"));
      content.dispatchEvent(new win.ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
      win.scrollTo(0, 0);
      return true;
    })()`,
    ready: "true",
  };
  // The place is in sight: below the bar, above the end of the note.
  const inSight = `(() => {
    const place = ${DOC}.querySelector(".cm-find-current")?.getBoundingClientRect();
    const bar = ${DOC}.querySelector(".cm-find").getBoundingClientRect();
    const body = ${DOC}.querySelector(".note-body").getBoundingClientRect();
    return place !== undefined && bar.top >= body.top - 1 && place.top >= bar.bottom && place.bottom <= body.bottom;
  })()`;
  const farOff = (words) => [
    long,
    ...searchNote(words).slice(0, -1),
    { ...fillFind(0, words), ready: inSight },
  ];
  const base = { maxBytes: 600 * KB, look: "hangar", check: true };
  const hub = (name, title, steps, more = {}) => ({
    ...base,
    name,
    file: `hangar-note-${name}`,
    steps: [{ ready: count(".note-row, .card-open", 7) }, ...openNote(title), ...steps],
    ...more,
  });
  const sticky = (name, steps, more = {}) => ({
    ...base,
    name,
    file: `hangar-note-${name}`,
    page: "sticky.html",
    boot: STICKY_BOOT,
    steps,
    ...more,
  });
  const locked = { page: "sticky.html?window=locked-note-0", boot: shows(".cm-content", "Router") };
  return [
    hub("find", "Weekly sync", searchNote("the", { next: 1 })),
    hub("find-marks", "Shell snippets", searchNote("`git")),
    hub("find-phone", "Weekly sync", searchNote("the", { replace: "a" }), {
      width: 420,
      boot: count(".note-row", 7),
    }),
    hub("find-long", "Weekly sync", farOff("**needle")),
    sticky("find-sticky-long", farOff("needle")),
    sticky("find-sticky", searchNote("the", { next: 1 })),
    sticky("find-sticky-replace", searchNote("the", { replace: "a" })),
    sticky("find-sticky-none", searchNote("mountain")),
    sticky("find-sticky-200", [resizeSticky(200, 160), ...searchNote("the", { next: 1 })]),
    sticky("find-sticky-200-replace", [
      resizeSticky(200, 160),
      ...searchNote("the", { replace: "a" }),
    ]),
    sticky("find-sticky-numbers", searchNote("the"), { storage: { [LINE_NUMBERS_KEY]: "1" } }),
    sticky("locked-sticky-open-find", searchNote("the", { next: 1 }), locked),
  ];
}

/** Check scenes of how much of an open note is colored, and of its line numbers (ADR 0057). */
function tintScenes() {
  const NOTES = {
    lemon: "Release checklist",
    mint: "Weekly sync",
    sky: "API ideas",
    rose: "Gift ideas",
  };
  const NUMBERS = { "hangar-note.area.lineNumbers": "1" };
  const scene = (name, steps, storage = {}) => ({
    name: `tint-${name}`,
    file: `hangar-note-tint-${name}`,
    check: true,
    maxBytes: 600 * KB,
    look: "hangar",
    storage,
    steps: [{ ready: count(".note-row, .card-open", 7) }, ...steps],
  });
  const settings = [
    {
      run: click('.nav-foot-button[data-focus-id="settings"]'),
      ready: count(".settings-tab", 6),
    },
    { run: click('[data-section="appearance"]'), ready: count("input[name='appearance']", 13) },
  ];
  const themed = (theme) => [
    ...settings,
    {
      run: click(`input[name='appearance'][value='${theme}']`),
      ready: count(`html[data-appearance='${theme}']`, 1),
    },
    { run: click(".pane-head .icon-button"), ready: count(".note-row", 7) },
  ];
  const preview = {
    run: click(`button[aria-label="${uiText("notes.preview")}"]`),
    ready: shows(".note-preview"),
  };
  const sheet = [
    { run: click(".card-open", NOTES.lemon), ready: shows(".paper-sheet .cm-content") },
  ];
  const paper = [
    { ...scene("sheet", sheet), look: "paper" },
    { ...scene("sheet-numbers", sheet, NUMBERS), look: "paper" },
  ];
  const tinted = ["calm", "full"].flatMap((tint) => [
    ...Object.entries(NOTES).map(([color, title]) => scene(`${tint}-${color}`, openNote(title))),
    scene(`${tint}-numbers`, openNote(NOTES.lemon), NUMBERS),
    scene(`${tint}-preview`, [...openNote(NOTES.lemon), preview]),
    ...["paper", "fog", "contrast"].map((theme) =>
      scene(`${tint}-theme-${theme}`, [...themed(theme), ...openNote(NOTES.lemon)]),
    ),
    scene(`${tint}-settings`, [
      ...settings,
      {
        run: `(() => {
          ${DOC}.querySelector("input[name='noteTint']")?.closest("fieldset").scrollIntoView({ block: "center" });
          return true;
        })()`,
        ready: "true",
      },
      { run: BLUR, ready: "true" },
    ]),
  ]);
  // Twice: the samples of the fonts arrive after the first scroll and push the page down.
  const toEnd = {
    run: `document.fonts.ready.then(() => {
      const panel = ${DOC}.querySelector(".settings-panel");
      panel.scrollTop = panel.scrollHeight;
      return true;
    })`,
    ready: count("input[name='lineNumbers']", 1),
  };
  const numbers = scene("settings-numbers", [...settings, toEnd, toEnd]);
  return [...paper, ...tinted, numbers];
}

/** Check scenes of the tables and the "/" menu (ADR 0060), with a note pasted for them. */
function tableScenes() {
  const content = `${DOC}.querySelector(".cm-content")`;
  const paste = (text) => ({
    run: `(() => {
      const content = ${content};
      const win = content.ownerDocument.defaultView;
      content.focus();
      win.getSelection().selectAllChildren(content);
      content.dispatchEvent(new win.KeyboardEvent("keydown", { key: "a", code: "KeyA", keyCode: 65, ctrlKey: true, bubbles: true, cancelable: true }));
      const data = new win.DataTransfer();
      data.setData("text/plain", ${JSON.stringify(text)});
      content.dispatchEvent(new win.ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
      return true;
    })()`,
    ready: `(${content}.textContent.includes("Sam"))`,
  });
  const note = [
    "# Packing list",
    "",
    "| Item | Who | Note |",
    "|---|---|--:|",
    "| Tent 🏕️ | Sam | 1 |",
    "| 寝袋 | Kim | 2 |",
    "| Stove \\| gas | Alex | 12 |",
    "",
    "",
  ].join("\n");
  // The cursor into the last cell of the table, then one Tab back and forth, which aligns it.
  const inTable = {
    run: `(() => {
      const content = ${content};
      const win = content.ownerDocument.defaultView;
      const line = [...content.querySelectorAll(".cm-table-line")].at(-1);
      const first = content.ownerDocument.createTreeWalker(line, 4).nextNode();
      win.getSelection().collapse(first, Math.min(3, first.length));
      return new Promise((resolve) => setTimeout(() => {
        const init = { key: "Tab", code: "Tab", keyCode: 9, bubbles: true, cancelable: true };
        content.dispatchEvent(new win.KeyboardEvent("keydown", init));
        resolve(true);
      }, 400));
    })()`,
    ready: shows(".cm-table-bar:not([hidden])"),
  };
  const type = (text, ready) => ({
    run: `(() => {
      const content = ${content};
      return new Promise((resolve) => setTimeout(() => {
        content.ownerDocument.execCommand("insertText", false, ${JSON.stringify(text)});
        resolve(true);
      }, 300));
    })()`,
    ready,
  });
  const menu = shows(".cm-tooltip-autocomplete li");
  // A word selected, so the floating formatting bar stands there with all its buttons.
  const select = {
    run: `(() => {
      const content = ${content};
      const win = content.ownerDocument.defaultView;
      const line = [...content.querySelectorAll(".cm-line")].at(-1);
      const text = content.ownerDocument.createTreeWalker(line, 4).nextNode();
      win.getSelection().setBaseAndExtent(text, 0, text, 3);
      return true;
    })()`,
    ready: shows('.cm-format-bar:not([hidden]) [data-format="table"]'),
  };
  const states = {
    table: [paste(note), inTable],
    "slash-menu": [paste(`${note}Sam `), type("/", menu)],
    "slash-filter": [paste(`${note}Sam `), type("/ta", menu)],
    "format-eight": [paste(`${note}Sam brings the tent and the stove.`), select],
  };
  const sticky = Object.entries(states).flatMap(([state, steps]) =>
    [
      ["", []],
      ["-240", [resizeSticky(240, 320)]],
      ["-200", [resizeSticky(200, 300)]],
    ].map(([suffix, size]) => ({
      name: `${state}-sticky${suffix}`,
      file: `hangar-note-${state}-sticky${suffix}`,
      page: "sticky.html",
      boot: STICKY_BOOT,
      look: "hangar",
      check: true,
      maxBytes: 600 * KB,
      steps: [...size, ...steps],
    })),
  );
  const preview = {
    run: click(`button[aria-label="${uiText("notes.preview")}"]`),
    ready: shows(".note-preview table"),
  };
  const hub = Object.entries({ ...states, "table-preview": [paste(note), preview] }).map(
    ([state, steps]) => ({
      name: `${state}-hub`,
      file: `hangar-note-${state}-hub`,
      look: "hangar",
      check: true,
      maxBytes: 600 * KB,
      steps: [{ ready: count(".note-row, .card-open", 7) }, ...openNote("Weekly sync"), ...steps],
    }),
  );
  // An AI proposal over a table (ADR 0050): struck and new rows have to stand where they go, in
  // the columns of the others. The made-up answer changes one row in the middle and adds one.
  const rows = [
    "| Item | Who |",
    "|---|---|",
    "| Tent | Sam |",
    "| Stove | Kim |",
    "| Lamp | Al |",
  ];
  const columnsStand = `(() => {
    const rows = [...${DOC}.querySelector(".cm-table-block").children].filter(
      (row) => !row.classList.contains("cm-table-folded"),
    );
    const lefts = rows.map((row) =>
      [...row.querySelectorAll(".cm-table-cell")]
        .map((cell) => Math.round(cell.getBoundingClientRect().left))
        .join(),
    );
    const tops = rows.map((row) => row.getBoundingClientRect().top);
    const kinds = rows.map((row) =>
      row.classList.contains("cm-ai-removed") ? "-" : row.classList.contains("cm-ai-row") ? "+" : "=",
    );
    return kinds.join("") === "==-++=" &&
      tops.every((top, at) => at === 0 || top > tops[at - 1]) &&
      new Set(lefts).size === 1;
  })()`;
  const proposal = {
    name: "chat-table-hub",
    file: "hangar-note-chat-table-hub",
    look: "hangar",
    check: true,
    maxBytes: 600 * KB,
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...openNote("Weekly sync"),
      paste(["# Packing list", "", ...rows].join("\n")),
      ...askChat(columnsStand),
    ],
  };
  const stickyProposal = {
    ...proposal,
    name: "chat-table-sticky",
    file: "hangar-note-chat-table-sticky",
    page: "sticky.html",
    boot: STICKY_BOOT,
    steps: [
      resizeSticky(320, 420),
      paste(["# Packing list", "", ...rows].join("\n")),
      ...askChat(columnsStand),
    ],
  };
  return [...sticky, ...hub, proposal, stickyProposal];
}

/** Check scenes of the locked notes (ADR 0053, lockedMock.ts reads their names). */
function lockedScenes() {
  const open = (ready) => ({ run: click('[data-focus-id="locked"]'), ready });
  const card = (text) => shows(".locked-card", text);
  const press = (key, ready, values) => ({ run: click("button", uiText(key, values)), ready });
  const type = (selector, index, value) => `(() => {
    const input = ${DOC}.querySelectorAll(${JSON.stringify(selector)})[${index}];
    const win = input.ownerDocument.defaultView;
    Object.getOwnPropertyDescriptor(win.HTMLInputElement.prototype, "value").set.call(input, ${JSON.stringify(value)});
    input.dispatchEvent(new win.Event("input", { bubbles: true }));
    return true;
  })()`;
  const listed = count(".locked-list .note-row", 4);
  const code = [
    open(card(uiText("locked.introWhat"))),
    press("locked.setUp", shows(".locked-code")),
  ];
  const check = [...code, press("sharedNotes.continue", count(".locked-groups input", 2))];
  const hello = [
    ...check,
    { run: type(".locked-groups input", 0, "AAAA"), ready: "true" },
    { run: type(".locked-groups input", 1, "BBBB"), ready: "true" },
    press("locked.finish", card(uiText("locked.helloTitle"))),
  ];
  const note = [
    open(listed),
    { run: click(".locked-list .note-row", "Router"), ready: shows(".locked-note .cm-content") },
  ];
  const menu = [
    ...note,
    {
      run: click(`.locked-note button[aria-label="${uiText("notes.more")}"]`),
      ready: shows(".popup-menu"),
    },
  ];
  const pageMenu = {
    run: click('.locked-strip button[aria-haspopup="menu"]'),
    ready: shows(".popup-menu"),
  };
  const lock = [open(card(uiText("locked.closed"))), press("locked.unlockHello", listed)];
  const states = {
    intro: [open(card(uiText("locked.introWhat")))],
    elsewhere: [open(card(uiText("locked.already")))],
    code,
    check,
    hello,
    unconfirmed: [...hello, press("locked.helloUse", card(uiText("locked.helloUnconfirmed")))],
    unlock: [open(card(uiText("locked.closed")))],
    "unlock-code": [
      open(card(uiText("locked.closed"))),
      press("locked.typeCode", shows(".shared-code-input")),
      { run: type(".shared-code-input", 0, "WRONG"), ready: "true" },
      press("sharedNotes.unlockButton", card(uiText("locked.errWrongCode"))),
      { run: click(".locked-lost summary"), ready: shows(".locked-lost[open]") },
    ],
    "unlock-former": [open(card(uiText("locked.closed")))],
    missing: [open(card(uiText("locked.folderMissing")))],
    "missing-ask": [
      open(card(uiText("locked.folderMissing"))),
      { run: click(".locked-lost summary"), ready: shows(".locked-lost[open]") },
      press("locked.startOver", shows(".locked-dialog")),
    ],
    unwatched: [open(card(uiText("locked.errNotWatched")))],
    list: lock,
    empty: [open(shows(".locked-list", uiText("locked.empty")))],
    note,
    menu,
    versions: [
      ...menu,
      press("versions.open", shows(".versions-page, .version-list, .single-main")),
    ],
    "hello-remove": [
      ...lock,
      pageMenu,
      press("locked.helloRemove", shows(".locked-dialog", uiText("locked.helloRemoveAsk"))),
    ],
    trash: [open(listed), pageMenu, press("notes.trash", count(".locked-trash-row", 2))],
    news: [open(listed)],
    "read-only": [open(listed)],
    older: [
      open(listed),
      { run: click(".locked-list .note-row", "Bank"), ready: shows(".locked-note-line") },
    ],
    failed: [
      ...note,
      {
        run: `(() => {
          ${DOC}.querySelector(".locked-note .cm-content").focus();
          return ${DOC}.execCommand("insertText", false, " Done.");
        })()`,
        ready: shows(".locked-note", uiText("locked.saveFailed")),
      },
    ],
    covered: [
      ...note,
      {
        run: `(() => { ${DOC}.defaultView.lockedCover(); return true; })()`,
        ready: card(uiText("locked.closed")),
      },
    ],
    ask: [
      ...openNote("Release checklist"),
      {
        run: click(`button[aria-label="${uiText("notes.more")}"]`),
        ready: shows(".popup-menu"),
      },
      press("locked.lockNote", shows(".locked-dialog")),
    ],
    settings: [
      { run: click('[data-focus-id="settings"]'), ready: shows(".settings-tabs, [role=tablist]") },
      {
        run: click("[role=tab]", uiText("settings.sectionNotes")),
        ready: count('input[name="lockedMinutes"]', 3),
      },
    ],
  };
  const hub = Object.entries(states).map(([state, steps]) => ({
    name: `locked-${state}`,
    file: `hangar-note-locked-${state}`,
    maxBytes: 600 * KB,
    look: "hangar",
    check: true,
    steps: [{ ready: count(".note-row, .card-open", 7) }, ...steps],
  }));
  const phone = [
    "intro",
    "elsewhere",
    "code",
    "unlock",
    "list",
    "note",
    "trash",
    "news",
    "ask",
    "versions",
    "hello-remove",
  ].map((state) => ({
    ...hub.find((scene) => scene.name === `locked-${state}`),
    name: `locked-${state}-narrow`,
    file: `hangar-note-locked-${state}-narrow`,
    width: 420,
    boot: count(".note-row", 7),
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...(state === "ask" ? [] : [{ run: click(".edge-toggle"), ready: shows(".nav-overlay") }]),
      ...states[state],
    ],
  }));
  const stickies = ["covered", "open", "other", "asking", "gone"].map((state) => ({
    name: `locked-sticky-${state}`,
    file: `hangar-note-locked-sticky-${state}`,
    maxBytes: 300 * KB,
    page: "sticky.html?window=locked-note-0",
    look: "hangar",
    check: true,
    boot: state === "open" ? shows(".locked-sticky .cm-content", "Router") : shows(".locked-cover"),
    steps:
      state === "asking"
        ? [press("sharedNotes.unlockButton", shows(".locked-cover", uiText("locked.helloHint")))]
        : [],
  }));
  // More text than the window shows: typed at its end, only the text scrolls, the header with its
  // lock and its close button stays, and the cursor is in sight.
  const typedAtEnd = {
    run: `(() => {
      const doc = ${DOC};
      const text = doc.querySelector(".cm-content");
      text.focus();
      doc.getSelection().selectAllChildren(text);
      doc.getSelection().collapseToEnd();
      return doc.execCommand("insertText", false, "The end.");
    })()`,
    ready: `(() => {
      const doc = ${DOC};
      const box = (selector) => doc.querySelector(selector)?.getBoundingClientRect();
      const [head, text] = [".note-head", ".cm-scroller"].map(box);
      const cursor = doc.getSelection().getRangeAt(0).getClientRects()[0];
      return Boolean(
        head && text && cursor && head.top === 0 && text.bottom <= doc.documentElement.clientHeight &&
          cursor.top >= text.top && cursor.bottom <= text.bottom + 1,
      );
    })()`,
  };
  const long = [
    [200, 200, "hangar", ""],
    [320, 160, "hangar", ""],
    [240, 200, "paper", ""],
    [200, 160, "hangar", "-failed"],
    [200, 160, "hangar", "-older"],
  ].map(([width, height, look, notice]) => ({
    ...stickies[1],
    name: `locked-sticky-open-long-${width}${notice}`,
    file: `hangar-note-locked-sticky-open-long-${width}${notice}`,
    look,
    steps: [
      resizeSticky(width, height),
      // An older state is read-only.
      ...(notice === "-older" ? [] : [typedAtEnd]),
      ...(notice === "" ? [] : [{ ready: shows(".note-message") }]),
    ],
  }));
  return [
    ...hub,
    ...phone,
    ...stickies,
    ...long,
    // The smallest window shows the words and the button without scrolling, whatever it says.
    ...stickies
      .filter((each) => each.name !== "locked-sticky-open")
      .map((each) => {
        const name = each === stickies[0] ? "locked-sticky-200" : `${each.name}-narrow`;
        const fits = `(() => {
          const cover = ${DOC}.querySelector(".locked-cover");
          return cover.scrollHeight <= cover.clientHeight && cover.scrollWidth <= cover.clientWidth;
        })()`;
        return {
          ...each,
          name,
          file: `hangar-note-${name}`,
          steps: [...each.steps, resizeSticky(200, 160), { ready: fits }],
        };
      }),
  ];
}

/**
 * Check scenes of the calm sticky notes (ADR 0064): at rest and under the pointer, private, shared
 * and locked, down to 200 px, and with text that is not saved (mock.ts fails or never answers).
 */
function calmScenes() {
  const over = { hover: { selector: ".note > .note-body, .locked-cover", index: 0 } };
  const typed = {
    run: `(() => {
      ${DOC}.querySelector(".note .cm-content").focus();
      return ${DOC}.execCommand("insertText", false, " Done.");
    })()`,
    ready: "true",
  };
  const scene = (name, more = {}) => ({
    name,
    file: `hangar-note-${name}`,
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [{ run: BLUR, ready: "true" }],
    ...more,
  });
  const small = [{ run: BLUR, ready: "true" }, resizeSticky(200, 160)];
  const shared = { page: "sticky.html?window=shared-note-0", boot: SHARED_STICKY_BOOT };
  const locked = {
    page: "sticky.html?window=locked-note-0",
    boot: shows(".locked-sticky .cm-content", "Router"),
  };
  const toEnd = {
    run: `(() => {
      const text = ${DOC}.querySelector(".note .cm-scroller");
      text.scrollTop = text.scrollHeight;
      return true;
    })()`,
    ready: "true",
  };
  const rest = { run: BLUR, ready: "true" };
  const states = {
    faded: [
      rest,
      { ready: shows(".note.faded") },
      // The fade waits 400 ms and takes 240 ms (styles.css, .note.faded).
      {
        run: "window.__waited = performance.now(); true",
        ready: "performance.now() - window.__waited > 900",
      },
    ],
    rolled: [
      {
        run: `(() => {
          const title = ${DOC}.querySelector(".note-head [data-tauri-drag-region]");
          title.dispatchEvent(
            new MouseEvent("mousedown", { bubbles: true, button: 0, detail: 2 }),
          );
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".note.rolled") !== null)`,
      },
      {
        run: `(() => {
          document.querySelector(".window").style.height = "36px";
          return true;
        })()`,
        ready: `(${DOC}.documentElement.clientHeight === 36)`,
      },
      rest,
    ],
    chat: openChat(),
    find: [
      {
        run: `(() => {
          const win = ${DOC}.defaultView;
          const text = ${DOC}.querySelector(".note .cm-content");
          text.focus();
          return text.dispatchEvent(
            new win.KeyboardEvent("keydown", { key: "f", code: "KeyF", keyCode: 70, ctrlKey: true, bubbles: true, cancelable: true }),
          ) || true;
        })()`,
        ready: shows(".cm-find"),
      },
    ],
    outside: [typed, { ready: shows(".note-message") }],
    readonly: [rest, { ready: shows(".note-message") }],
    failed: [typed, { ready: shows(".note-message") }],
  };
  return [
    scene("calm-rest"),
    scene("calm-hover", over),
    scene("calm-numbers", { storage: { [LINE_NUMBERS_KEY]: "1" }, steps: [typed] }),
    scene("calm-tabs", { steps: [{ run: BLUR, ready: count(".note-tab", 3) }] }),
    scene("calm-waiting", { steps: [typed, { ready: shows(".note-head-unsaved") }] }),
    scene("calm-failed", { steps: [typed, { ready: shows(".note-message") }] }),
    // At the narrowest and beside the buttons; the mark stays under the pointer.
    ...[200, 240, 320].flatMap((width) =>
      [
        ["calm", {}],
        ["shared-sticky-calm", shared],
        ["locked-sticky-open-calm", locked],
      ].flatMap(([name, kind]) => {
        const steps = [resizeSticky(width, 200), typed, { ready: shows(".note-head-unsaved") }];
        return [
          scene(`${name}-${width}-waiting`, { ...kind, steps }),
          scene(`${name}-${width}-waiting-hover`, { ...kind, steps, ...over }),
        ];
      }),
    ),
    // The foot of a long and of a scrolled note.
    ...[200, 240, 320].flatMap((width) => [
      scene(`calm-foot-${width}`, { steps: [resizeSticky(width, 200)], ...over }),
      scene(`calm-foot-${width}-end`, { steps: [resizeSticky(width, 200), toEnd], ...over }),
    ]),
    // Every state a note can be in, at rest and under the pointer.
    ...Object.entries(states).flatMap(([name, steps]) => [
      scene(`calm-state-${name}`, { steps }),
      scene(`calm-state-${name}-hover`, {
        steps,
        hover: { selector: name === "rolled" ? ".note-head" : over.hover.selector, index: 0 },
      }),
    ]),
    scene("calm-low", { steps: [{ run: BLUR, ready: "true" }, resizeSticky(300, 200)] }),
    scene("calm-low-hover", { steps: [resizeSticky(300, 200)], ...over }),
    scene("calm-200", { steps: small }),
    scene("calm-200-hover", { steps: small, ...over }),
    scene("calm-200-failed", {
      steps: [resizeSticky(200, 200), typed, { ready: shows(".note-message") }],
    }),
    scene("shared-sticky-calm", shared),
    scene("shared-sticky-calm-hover", { ...shared, ...over }),
    scene("shared-sticky-calm-200", { ...shared, steps: small }),
    scene("locked-sticky-open-calm", locked),
    scene("locked-sticky-open-calm-hover", { ...locked, ...over }),
    scene("locked-sticky-open-calm-200", { ...locked, steps: small }),
  ];
}

/** Check scenes of the introduction (ADR 0064): in the empty window, and again from Help. */
function introScenes() {
  const scene = (name, more = {}) => ({
    name,
    file: `hangar-note-${name}`,
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    boot: count(".intro-step", 3),
    steps: [],
    ...more,
  });
  const dialog = [
    {
      run: `(() => {
        ${DOC}.defaultView.dispatchEvent(
          new KeyboardEvent("keydown", { key: "k", code: "KeyK", ctrlKey: true, bubbles: true }),
        );
        return true;
      })()`,
      ready: shows(".command-palette"),
    },
    {
      run: click(".command-palette [role=option]", uiText("intro.title")),
      ready: shows("dialog .intro-steps"),
    },
  ];
  return [
    scene("intro"),
    scene("intro-narrow", { width: 420 }),
    scene("first-steps", { boot: HUB_BOOT, steps: dialog }),
    scene("first-steps-narrow", {
      boot: count(".note-row, .card-open", 7),
      steps: dialog,
      width: 420,
    }),
  ];
}

/**
 * Check scenes of the hint for a date (ADR 0067), the inbox note (ADR 0068) and the preview of a
 * link (ADR 0069).
 */
function textScenes() {
  const type = (selector) => ({
    run: `(() => {
      const content = ${DOC}.querySelector(${JSON.stringify(selector)});
      content.focus();
      const view = content.ownerDocument.defaultView;
      content.dispatchEvent(new view.KeyboardEvent("keydown", { key: "End", code: "End", keyCode: 35, ctrlKey: true, bubbles: true, cancelable: true }));
      return true;
    })()`,
    ready: "true",
  });
  const write = (text) => ({
    run: `(() => ${DOC}.execCommand("insertText", false, ${JSON.stringify(text)}))()`,
    ready: shows(".cm-date-hint"),
  });
  const line = [
    { run: `(() => ${DOC}.execCommand("insertParagraph"))()`, ready: "true" },
    { run: `(() => ${DOC}.execCommand("insertParagraph"))()`, ready: "true" },
    write("morgen 14 Uhr Zahnarzt"),
  ];
  const app = (name, steps) => ({
    name,
    file: `hangar-note-${name}`,
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [{ ready: count(".note-row, .card-open", 7) }, ...steps],
  });
  return [
    app("date-hint", [...openNote("Gift ideas"), type(".note-body .cm-content"), ...line]),
    {
      name: "date-hint-sticky",
      file: "hangar-note-date-hint-sticky",
      check: true,
      maxBytes: 300 * KB,
      page: "sticky.html",
      look: "hangar",
      boot: STICKY_BOOT,
      steps: [type(".note .cm-content"), ...line],
    },
    app("inbox", []),
    app("link-preview", [
      ...openNote("Release checklist"),
      {
        run: `(() => {
          const link = ${DOC}.querySelector(".note-body [data-note-link]");
          link.dispatchEvent(new (link.ownerDocument.defaultView.MouseEvent)("mouseover", { bubbles: true }));
          return true;
        })()`,
        ready: shows(".link-preview:not([hidden]) h2"),
      },
    ]),
  ];
}

/**
 * The scenes: the README's first, in the order its images appear, then the ones only the user
 * guide shows, then the check scenes. `file`:
 * the image name without scheme; `maxBytes`: the size limit of one image; `page`: the harness page to load (default index.html, the main window); `look`:
 * the look the settings name (mock.ts reads it); `width`: a check scene's own window width in px,
 * also below --width's range (a phone); `storage`: more localStorage entries before the
 * app starts; `boot`: what must show for the app to count as started; `steps`: what to run once
 * the app is up, each followed by what must show before the next; `keys`: keys pressed into the
 * focused element at the end (CDP key names); `hover`: the element the pointer rests on for the
 * screenshot (default: none, the pointer leaves the window); `drag`: a press on `from` held down
 * and moved onto `to` (each `{ selector, text }`), the pointer left there for the screenshot;
 * `ready`: what must show once the keys and the drag are done; `closeUp`: the element whose left
 * edge starts a close-up, the window from there to its right edge enlarged to the full image
 * (default: the whole window); `zoom`: the whole app in a window this much smaller, enlarged to the
 * full image, so its texts read well in the README's small pictures (default 1); `check`: a scene for looking at a change, not a README image, run
 * only when named and only with `--out`; `media`: the CSS media type for the screenshot (`print`
 * for a print check), set once the scene is ready. The mock reads the scene's name too (mock.ts
 * `SCENE`).
 */
/** The long note of mock.ts with its outline, a folded section or alone in the window (ADR 0063). */
const SECTIONS_NOTE = "Handbuch Gartenverein";

const FOLD_TOOLS = {
  // The button behind the heading "Beete und Wasser".
  run: `(() => {
    const line = [...${DOC}.querySelectorAll(".cm-line")].find((each) => each.textContent.includes("Beete und Wasser"));
    line.querySelector(".cm-fold").click();
    return true;
  })()`,
  ready: shows(".cm-folded"),
};

const FOCUS_MODE = { keys: ["F11"], ready: shows(".notes-shell[data-focus]") };

function sectionScenes() {
  const scene = (name, steps, more = {}) => ({
    name: `sections-${name}`,
    file: `sections-${name}`,
    maxBytes: 900 * KB,
    look: "hangar",
    check: true,
    steps: [{ ready: count(".note-row, .card-open", 5) }, ...openNote(SECTIONS_NOTE), ...steps],
    ...more,
  });
  const preview = {
    run: click(`button[aria-label="${uiText("notes.preview")}"]`),
    ready: shows(".note-preview h2"),
  };
  const numbers = { storage: { "hangar-note.area.lineNumbers": "1" } };
  // From within the introduction to within the last section, over all that is folded.
  const selected = {
    // Again until it stands: the note takes the focus a little after it is open.
    ready: `(() => {
      const doc = ${DOC};
      const lines = [...doc.querySelectorAll(".cm-content .cm-line")].filter((line) => line.textContent.trim() !== "");
      const texts = (line) => {
        const walker = doc.createTreeWalker(line, NodeFilter.SHOW_TEXT);
        return walker.nextNode();
      };
      doc.querySelector(".cm-content").focus();
      const [from, to] = [texts(lines[1]), texts(lines.at(-1))];
      doc.getSelection().setBaseAndExtent(from, Math.min(8, from.length), to, Math.min(3, to.length));
      return doc.querySelector(".cm-folded-on") !== null;
    })()`,
  };
  const markInSight = {
    run: `(${DOC}.querySelector(".cm-folded-on").scrollIntoView({ block: "center" }), true)`,
    ready: shows(".cm-folded-on"),
  };
  const find = searchNote("Beete", { next: 1 });
  const replace = searchNote("Beete", { replace: "Gärten" });
  const wide = { width: 1920 };
  const narrow = { width: 420, boot: count(".note-row, .card-open", 5) };
  const paper = { look: "paper" };
  return [
    // Beside the list the page is too narrow for the outline; with the sidebar folded it fits.
    scene("measure", []),
    scene("outline", [
      { run: click(".edge-toggle"), ready: shows('.notes-shell[data-side="closed"]') },
    ]),
    scene("outline-wide", [], wide),
    scene("outline-wide-numbers", [], { ...wide, ...numbers }),
    scene("preview-wide", [preview], wide),
    scene("folded", [FOLD_TOOLS]),
    scene("folded-wide", [FOLD_TOOLS], wide),
    scene("selected", [FOLD_TOOLS, selected, markInSight]),
    scene("selected-paper", [FOLD_TOOLS, selected, markInSight], paper),
    scene("find", find, wide),
    scene("find-replace", replace, wide),
    scene("find-paper", find, { ...wide, ...paper }),
    scene("focus", [], FOCUS_MODE),
    scene("focus-wide", [], { ...wide, ...FOCUS_MODE }),
    scene("paper", [], paper),
    scene("paper-wide", [], { ...wide, ...paper }),
    scene("paper-focus", [], { ...paper, ...FOCUS_MODE }),
    {
      ...SCENES.find(({ name }) => name === "locked"),
      name: "sections-locked-focus",
      file: "sections-locked-focus",
      check: true,
      zoom: undefined,
      ...FOCUS_MODE,
    },
    {
      ...SCENES.find(({ name }) => name === "shared-page"),
      name: "sections-shared-focus",
      file: "sections-shared-focus",
      check: true,
      zoom: undefined,
      ...FOCUS_MODE,
    },
    scene("narrow", [], narrow),
    scene("narrow-folded", [FOLD_TOOLS], narrow),
    scene("narrow-focus", [], { ...narrow, ...FOCUS_MODE }),
  ];
}

/**
 * Check scenes of callouts, the preview, the task board, merging and link suggestions, in the
 * window as it is and 420 px wide.
 */
function writingScenes() {
  const key = (name, code, more) => `(() => {
    const target = ${DOC}.querySelector(".note-body .cm-content");
    target.focus();
    target.dispatchEvent(new KeyboardEvent("keydown", { key: "${name}", code: "${code}", ${more}, bubbles: true, cancelable: true }));
    return true;
  })()`;
  const palette = (text, ready) => [
    { run: key("k", "KeyK", "ctrlKey: true"), ready: shows(".command-palette[open] .command-row") },
    { run: click(".command-row", uiText(text)), ready },
  ];
  const open = openNote("Reise planen");
  const kinds = {
    callouts: open,
    preview: [...open, ...palette("notes.preview", shows(".note-preview .md-callout"))],
    board: [...open, ...palette("board.title", shows(".task-board .board-card"))],
    merge: [
      { run: modClick(".note-row, .card-open", "Reading list"), ready: "true" },
      {
        run: modClick(".note-row, .card-open", "Gift ideas"),
        ready: shows(`[aria-label="${uiText("restructure.mergeItem")}"]`),
      },
      {
        run: click(`[aria-label="${uiText("restructure.mergeItem")}"]`),
        ready: shows(".merge-dialog[open]"),
      },
    ],
    links: [
      ...open,
      {
        run: key("Enter", "Enter", "altKey: true, shiftKey: true"),
        ready: shows(".cm-link-box button"),
      },
    ],
  };
  return Object.entries(kinds).flatMap(([kind, steps]) =>
    // The board in the wide window is the README's scene task-board.
    (kind === "board" ? [420] : [undefined, 420]).map((width) => ({
      name: `write-${kind}${width === undefined ? "" : "-narrow"}`,
      file: `hangar-note-write-${kind}${width === undefined ? "" : "-narrow"}`,
      check: true,
      ...(width === undefined ? {} : { width }),
      boot: count(".note-row, .card-open", 7),
      maxBytes: 400 * KB,
      look: "hangar",
      steps: [{ ready: count(".note-row, .card-open", 7) }, ...steps],
    })),
  );
}

/** The list with symbols, pictures and each spacing (ADR 0079 to 0081), check only. */
function markScenes() {
  const scene = (name, more = {}, steps = []) => ({
    name,
    file: `hangar-note-${name}`,
    check: true,
    maxBytes: 600 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row, .card-open", 5) },
      { ready: count(".note-picture img, .card-picture img", 2) },
      ...steps,
      { run: BLUR, ready: "true" },
    ],
    ...more,
  });
  const narrow = { width: 420, boot: count(".note-row, .card-open", 5) };
  const menu = [
    {
      run: `(() => {
        ${DOC}.querySelector(".note-item, .paper-card").dispatchEvent(
          new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 420, clientY: 120 }),
        );
        return true;
      })()`,
      ready: shows(".popup-menu .menu-label", uiText("symbol.menu")),
    },
    { run: click(".popup-menu button", uiText("symbol.menu")), ready: shows(".symbol-picker") },
  ];
  return [
    scene("marks-list"),
    scene("marks-compact"),
    scene("marks-airy"),
    scene("marks-narrow", narrow),
    scene("marks-narrow-compact", narrow),
    scene("marks-paper", { look: "paper" }),
    scene("marks-paper-compact", { look: "paper" }),
    scene("marks-paper-airy", { look: "paper" }),
    scene("marks-paper-narrow", { look: "paper", ...narrow }),
    { ...scene("marks-menu"), steps: [{ ready: count(".note-row", 5) }, ...menu] },
    {
      ...scene("marks-settings"),
      steps: [
        { ready: count(".note-row", 5) },
        {
          run: click('.nav-foot-button[data-focus-id="settings"]'),
          ready: count(".settings-tab", 6),
        },
        {
          run: click('[data-section="appearance"]'),
          ready: count("[data-section='appearance'][aria-selected='true']", 1),
        },
        {
          run: `(() => {
            ${DOC}.querySelector('input[name="listPictures"]').scrollIntoView({ block: "center" });
            return true;
          })()`,
          ready: "true",
        },
      ],
    },
  ];
}

/** What the window kept of the notes side by side (ADR 0071): private notes by their IDs. */
const keptPanes = (layout, ids) => ({
  "hangar-note.area.panes": JSON.stringify({
    layout,
    focus: 0,
    notes: ids.map((id) => (id === null ? null : { folderKey: "general", id })),
    ratios: {},
  }),
});

const SCENES = [
  // The README's, in its order; the guide shows them too, but the hero and "find-replace".
  {
    // The hero: the Hangar look with the sidebar (levels, All notes, the project folders, the
    // colors), the dense list in the "Private" level and the release checklist open beside it in
    // its color, with its progress and the orange accent on the chosen row.
    name: "overview",
    file: "hangar-note",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Release checklist"),
      { ready: shows(".note-backlinks .note-backlink", "Weekly sync") },
    ],
  },
  {
    // Notes side by side (ADR 0071): the trip large with its map, its budget and the packing list
    // beside it, each in its color; the frame marks the trip as the note in use.
    name: "side-by-side",
    file: "hangar-note-side-by-side",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.15,
    storage: keptPanes("mainStack", ["e5f6a1b2c3d4", "c0a1b2c3d4e4", "c0a1b2c3d4e5"]),
    steps: [
      { ready: shows(".note-pane .cm-content", "Packing list") },
      {
        ready: `(${count(".note-pane .cm-calc", 4)} && ${DOC}.querySelector(".cm-note-image img")?.complete === true)`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // A sticky note on the desktop with its line numbers on: the switch at the start of its status
    // line, the cursor in the text and the formatting bar shown while it is being written. A second
    // one is docked below it, beside a drawn program window and above a drawn taskbar (sticky.html).
    name: "sticky",
    file: "hangar-note-sticky",
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    storage: { [LINE_NUMBERS_KEY]: "1" },
    boot: STICKY_BOOT,
    steps: [
      { ready: `(${shows(".cm-lineNumbers")} && ${shows('.footer-switch[aria-checked="true"]')})` },
      {
        run: `(() => { ${DOC}.querySelector(".note .cm-content").focus(); return true; })()`,
        ready: shows(".format-bar"),
      },
      {
        run: "window.addSecondNote()",
        ready: `(document.querySelector("#second")?.contentDocument?.querySelector(".note .cm-content")?.textContent.includes("Gift ideas") === true)`,
      },
    ],
    // From the end of the text (where the cursor starts) onto the end of "Pack the rain jacket".
    // Language neutral (the line number, not the status line's words), so the scene runs with
    // --lang as well.
    keys: ["ArrowUp", "End"],
    ready: `(${DOC}.querySelector(".cm-activeLineGutter")?.textContent.trim() === "4")`,
    // At rest its tools are out of sight (ADR 0064).
    hover: { selector: ".note > .note-body", index: 0 },
  },
  // "Ask your notes": the question, the answer and the notes it comes from, the text of the first one
  // open.
  {
    ...askScene("answer", undefined, [
      {
        run: click(".ask-source details > summary"),
        ready: shows(".ask-source details[open]"),
      },
      {
        // The note went whole, and its box scrolls: down to the tasks the answer speaks of.
        run: `(() => {
          const box = ${DOC}.querySelector(".ask-source details[open] .ask-passage");
          const lines = box.textContent.split("\\n");
          const task = lines.findIndex((line) => line.startsWith("- ["));
          box.scrollTop = (box.scrollHeight * task) / lines.length;
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".ask-source details[open] .ask-passage").scrollTop > 0)`,
      },
    ]),
    name: "ask",
    file: "hangar-note-ask",
    check: false,
    zoom: 1.2,
  },
  {
    // The chat with an AI in a note (ADR 0050): the last two lines of the weekly sync became tasks,
    // the old ones struck through above the new ones, with "Keep" and "Discard" under them. The
    // model is one on this computer.
    name: "chat",
    file: "hangar-note-chat",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.3,
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      ...askChat(shows(".chat-decide")),
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Choosing the chat's model (ADR 0056): the models by provider with their search, and the levels
    // of the chosen one below them.
    name: "models",
    file: "hangar-note-models",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.3,
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      ...openPicker("Claude Sonnet"),
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // The task board (ADR 0077): the kitchen's tasks in three columns, with due dates and subtasks.
    name: "task-board",
    file: "hangar-note-task-board",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.2,
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Kitchen renovation"),
      {
        run: `(() => {
          ${DOC}.body.dispatchEvent(new KeyboardEvent("keydown", { key: "k", code: "KeyK", ctrlKey: true, bubbles: true, cancelable: true }));
          return true;
        })()`,
        ready: shows(".command-palette[open] .command-row"),
      },
      { run: click(".command-row", uiText("board.title")), ready: count(".board-card", 7) },
      { run: BLUR, ready: "true" },
    ],
  },
  // The month with its tasks and notes of days, today's tasks below it.
  { ...dayScene({ name: "calendar", place: "calendar" }), check: false, maxBytes: 300 * KB },
  {
    // Locked notes (ADR 0053), unlocked with Windows Hello: the list, the colors, the open note and
    // its footer as in the normal view, with a lock at every title and "Lock now" above the list.
    name: "locked",
    file: "hangar-note-locked",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.2,
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('[data-focus-id="locked"]'),
        ready: shows(".locked-card", uiText("locked.closed")),
      },
      {
        run: click("button", uiText("locked.unlockHello")),
        ready: count(".locked-list .note-row", 4),
      },
      {
        run: click(".locked-list .note-row", "Router"),
        ready: shows(".locked-note .cm-content", "Guests"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Files attached to a note (ADR 0065): four made-up ones as cards, below a box for an important
    // line (ADR 0078), enlarged to the open note.
    name: "files",
    file: "hangar-note-files",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.2,
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Kitchen renovation"),
      { ready: `(${count(".note-file-card[aria-label]", 4)} && !${shows(".note-file-missing")})` },
    ],
  },
  {
    // Find and replace (ADR 0058): "release" searched in the checklist, the second of its matches
    // the current one, and the word for the replacement typed.
    name: "find-replace",
    file: "hangar-note-find-replace",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.3,
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...openNote("Release checklist"),
      ...searchNote("release", { replace: "launch", next: 1 }),
    ],
  },
  {
    // The Paper look: the notes as cards on a table, each in its color with its first lines.
    name: "paper",
    file: "hangar-note-paper",
    maxBytes: 300 * KB,
    look: "paper",
    zoom: 1.1,
    steps: [{ ready: count(".note-row, .paper-card, .card", 7) }, { run: BLUR, ready: "true" }],
  },
  {
    // Shared project notes (ADR 0021): the shared notes of atlas-web open, as rows under its
    // private notes, with the quiet line of what is not committed yet; a private note open beside
    // them (the bug triage, as the deploy steps show in the links scene already).
    name: "shared-open",
    file: "hangar-note-shared",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.1,
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      { ready: shows(".shared-hints") },
      ...openNote("Bug triage"),
    ],
  },
  // The user guide's alone, in the order it shows them.
  {
    // Images in notes (ADR 0038): the trip with a route map pasted into it, enlarged to the open
    // note, with the pointer on the handle in the map's lower right corner.
    name: "images",
    file: "hangar-note-images",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Trip to the coast"),
      {
        ready: `(${count(".cm-image-handle", 1)} && ${DOC}.querySelector(".cm-note-image img")?.complete === true)`,
      },
    ],
    hover: { selector: ".cm-image-handle", index: 0 },
    closeUp: ".hangar-head",
  },
  {
    // The bar over a selection (ADR 0040), enlarged to the open note: words in bold selected with
    // Shift and the arrow keys, so "Bold" is pressed and the line shows its marks.
    name: "format-bar",
    file: "hangar-note-format-bar",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      {
        run: `(() => { ${DOC}.querySelector(".note-body .cm-content").focus(); return true; })()`,
        ready: "true",
      },
    ],
    // From the end of the text up to the first line below the title, then over the bold words.
    keys: [
      ...Array(12).fill("ArrowUp"),
      "End",
      ...Array(3).fill("ArrowLeft"),
      ...Array("first for our own team".length).fill("Shift+ArrowLeft"),
    ],
    ready: shows('.cm-format-bar:not([hidden]) [data-format="bold"][aria-pressed="true"]'),
    closeUp: ".hangar-head",
  },
  {
    // Links between notes (ADR 0016 and 0024): atlas-web's deploy steps with links to two notes of
    // its project, and under the text "Links to this note" with the release checklist in "Private"
    // and the bug triage of the same project.
    name: "links",
    file: "hangar-note-links",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".note-row", "Deploy steps") },
      ...openNote("Deploy steps"),
      {
        ready: `(${shows(".cm-note-link", "Bug triage")} && ${count(".note-backlinks .note-backlink", 2)})`,
      },
    ],
  },
  {
    // Calculations in a note (ADR 0047), enlarged to the open note: results pale behind their "=",
    // and one already written into the text.
    name: "sums",
    file: "hangar-note-sums",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 8) },
      ...openNote("Trip budget"),
      { ready: count(".cm-calc", 4) },
    ],
    closeUp: ".hangar-head",
  },
  {
    // The quick search (ADR 0017) over a calm desktop, first with the notes changed last, then with
    // "deploy" typed: the hits of every place, the first one chosen, so Enter opens it.
    name: "search",
    file: "hangar-note-search",
    maxBytes: 300 * KB,
    page: "search.html",
    look: "hangar",
    boot: SEARCH_BOOT,
    steps: [
      // Language neutral (the note titles are the mock's), so the scene runs with --lang as well.
      { ready: `(${shows(".quick-search-heading")} && ${shows(".quick-search-row")})` },
      {
        run: `(() => {
          window.__firstHeading = ${DOC}.querySelector(".quick-search-heading").textContent;
          const input = ${DOC}.querySelector(".quick-search-field input");
          input.focus();
          ${DOC}.execCommand("insertText", false, "deploy");
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".quick-search-heading")?.textContent !== window.__firstHeading && ${shows(".quick-search-title", "Deploy steps")})`,
      },
    ],
    ready: `(${DOC}.querySelector('.quick-search-row[aria-selected="true"]')?.textContent.includes("Deploy steps") === true)`,
  },
  {
    // Search filters (ADR 0025): "has:tasks" typed into the notes area's search lists the notes
    // with open tasks of every place, each with its project or "Private" and its count of ticked
    // items; the deploy steps open beside them. No suggestion list: it would cover the first hits
    // (the check scene filter-suggestions shows it). Language neutral (the English keys work in
    // every language).
    name: "search-tasks",
    file: "hangar-note-filters",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: `(() => {
          const input = ${DOC}.querySelector('input[type="search"]');
          input.focus();
          ${DOC}.execCommand("insertText", false, "has:tasks");
          return true;
        })()`,
        ready: `(${count(".note-row", 5)} && ${shows(".note-row", "Bug triage")} && !${shows(".note-row", "Reading list")})`,
      },
      {
        run: click(".note-row", "Deploy steps"),
        ready: shows(".note-body .cm-content", "Promote staging"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Colors of one's own (ADR 0041): the settings with the sixteen fixed colors and six own
    // ones, the picker open on one of them with its preview in light and dark.
    name: "colors",
    file: "hangar-note-colors",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.35,
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      { run: click('[data-section="colors"]'), ready: count(".own-color", 6) },
      {
        run: click("[data-own-color]"),
        ready: count(".color-picker[open] .color-sample", 2),
      },
      {
        // The row of colors to the top, clear of the picker, whatever settings stand above it.
        run: `(() => {
          const row = ${DOC}.querySelector(".swatch.add");
          let box = row;
          while (box && box.scrollHeight <= box.clientHeight) box = box.parentElement;
          if (!row || !box) return false;
          box.scrollTop += row.getBoundingClientRect().top - box.getBoundingClientRect().top - 44;
          return true;
        })()`,
        ready: "true",
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // The archive (ADR 0032): with "All notes" chosen, its page from the sidebar's bottom row lists
    // six finished notes of three places, newest change first, each naming its place, with
    // "Bring back" and a delete button.
    name: "archive",
    file: "hangar-note-archive",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 5) },
      { run: click('.nav-item[data-nav="all"]'), ready: count(".note-row", 11) },
      {
        run: click('[data-focus-id="archive"]'),
        ready: `(${count(".trash-row", 6)} && ${shows(".trash-row .note-row-project", "atlas-api")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Send to Hangar (ADR 0020): "Send to Hangar" from the gift ideas' "…" menu, the dialog
    // with the running agent sessions (the active one first, one waiting for the person, one
    // without a title, one with a title too long for its row); behind it "API ideas" waits in
    // Hangar with its small mark in the list. Language neutral (the mock's titles and the menu
    // item's key).
    name: "to-hangar",
    file: "hangar-note-to-hangar",
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: `(${count(".note-row", 7)} && ${shows(".note-row-hangar")})` },
      ...openNote("Gift ideas"),
      {
        run: click('.hangar-head button[aria-haspopup="menu"]:has(svg)'),
        ready: shows('.popup-menu [data-menu-key="hangar"]'),
      },
      {
        run: click('.popup-menu [data-menu-key="hangar"]'),
        ready: count(".to-hangar-session", 4),
      },
    ],
  },
  {
    // Sticky notes as tabs (ADR 0043): three notes in one window, each tab in its note's color, on
    // the drawn desktop of the scene "sticky" (sticky.html).
    name: "tabs",
    file: "hangar-note-tabs",
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [{ ready: count(".note-tab", 3) }],
    // The plus and the crosses show under the pointer (ADR 0064).
    hover: { selector: ".note > .note-body", index: 0 },
  },
  {
    // Open tasks (ADR 0016) by due date (ADR 0036): the open tasks of "All notes" under Overdue,
    // Today, This week, Later and No date, each note in its color, each date as a badge (the
    // overdue one in red with its words). The dates stand in the notes of the mock.
    name: "tasks",
    file: "hangar-note-tasks",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.2,
    steps: [
      { ready: count(".note-row", 7) },
      { run: click('.nav-item[data-nav="all"]'), ready: count(".note-row", 12) },
      {
        run: click('[data-focus-id="tasks"]'),
        ready: `(${count(".due-section", 5)} && ${shows(".due-badge.is-overdue")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // The color themes (ADR 0045) in the settings with their menu on the left (ADR 0044): Paper chosen for a
    // light system and Ocean for a dark one (mock.ts), so each image wears its theme.
    name: "themes",
    file: "hangar-note-themes",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.2,
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      { run: click('[data-section="appearance"]'), ready: count("input[name='appearance']", 13) },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Many notes at once (ADR 0033, ADR 0055): beside the open release checklist, five notes chosen
    // with Ctrl+click and Shift+click, each with its check mark, and the selection's bar at the foot
    // of the list with their number and its actions. How far a running action is shows only when it
    // takes longer, which five notes normally do not: that is the check scene selection-progress.
    name: "selection",
    file: "hangar-note-selection",
    maxBytes: 300 * KB,
    look: "hangar",
    zoom: 1.25,
    steps: [
      { ready: count(".note-row", 7) },
      // The sidebar folded: the list keeps its titles whole beside the check marks.
      { run: click(".edge-toggle"), ready: shows(".edge-toggle.collapsed") },
      ...openNote("Release checklist"),
      { run: modClick(".note-row", "API ideas"), ready: count(".note-item.selected", 1) },
      {
        run: modClick(".note-row", "Shell snippets", true),
        ready: `(${count(".note-item.selected", 5)} && ${shows(".selection-bar")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  // From here on check scenes.
  ...writingScenes(),
  ...markScenes(),
  ...["empty", "review", "many", "message", "nothing", "error"].map((state) => askScene(state)),
  ...["empty", "review", "many", "message", "answer", "nothing", "error"].map((state) =>
    askScene(state, 420),
  ),
  ...toolsScenes(),
  ...textScenes(),
  ...calmScenes(),
  ...introScenes(),
  dayScene({ name: "today", place: "day" }),
  ...["day", "calendar"].flatMap((place) => [
    dayScene({ name: `${viewName(place)}-narrow`, place, width: 420 }),
    dayScene({ name: `${viewName(place)}-paper`, place, look: "paper" }),
  ]),
  {
    // Check only: attached files in the preview, one of them missing.
    name: "files-preview",
    file: "hangar-note-files-preview",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      ...openNote("Release checklist"),
      {
        run: click(`button[aria-label="${uiText("notes.preview")}"]`),
        ready: count(".note-preview .note-file-card[aria-label]", 3),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only: attached files on a sticky note.
    name: "files-sticky",
    file: "hangar-note-files-sticky",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [{ ready: count(".note-file-card[aria-label]", 2) }, { run: BLUR, ready: "true" }],
  },
  {
    // Check only: the key of a note from a screen area (ADR 0066).
    name: "settings-clip",
    file: "hangar-note-settings-clip",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row, .card-open", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      {
        run: click('[data-section="shortcuts"]'),
        ready: count("[data-section='shortcuts'][aria-selected='true']", 1),
      },
      {
        run: `(() => {
          const titles = [...${DOC}.querySelectorAll("label")];
          const field = titles.find((each) => each.textContent.includes(${JSON.stringify(uiText("settings.screenClipShortcut"))}));
          if (!field) throw new Error("no field");
          field.scrollIntoView({ block: "center" });
          return true;
        })()`,
        ready: shows("label", uiText("settings.screenClipShortcut")),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  ...chatScenes(),
  ...findScenes(),
  ...tableScenes(),
  ...lockedScenes(),
  {
    // Check only (ADR 0039): a card of the free board under the pointer, over the others, which
    // stay where they are; no category lit and no label at the pointer while it is on the board.
    name: "paper-drag",
    file: "hangar-note-paper-drag",
    check: true,
    maxBytes: 300 * KB,
    look: "paper",
    steps: [{ ready: count(".paper-grid.free .card", 7) }],
    drag: {
      from: { selector: ".card-open", text: "API ideas" },
      to: { selector: ".card-open", text: "Weekly sync" },
    },
    ready: `(${shows(".card.dragging", "API ideas")} && ${count(".card.dragging", 1)} && ${DOC}.querySelector(".drag-ghost") === null)`,
  },
  {
    // Check only (ADR 0039): the same with cards that snap to the grid; the outline shows where the
    // card will lie, and the switch at the top right shows the choice.
    name: "paper-snap",
    file: "hangar-note-paper-snap",
    check: true,
    maxBytes: 300 * KB,
    look: "paper",
    steps: [
      { ready: count(".paper-grid.free .card", 7) },
      { ready: count('[data-card-mode="snap"][aria-checked="true"]', 1) },
    ],
    drag: {
      from: { selector: ".card-open", text: "API ideas" },
      to: { selector: ".card-open", text: "Weekly sync" },
    },
    ready: `(${shows(".card.dragging", "API ideas")} && ${count(".card-landing", 1)})`,
  },
  {
    // The categories: the pills above the colors, the list with their small dots, and the trip
    // being dragged by its row onto "Personal": every pill outlined as a drop target, "Personal"
    // lit under the pointer and the note's title following it.
    name: "categories",
    file: "hangar-note-categories",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [{ ready: count(".note-row", 7) }, ...openNote("API ideas")],
    drag: {
      from: { selector: ".note-row", text: "Trip to the coast" },
      to: { selector: ".nav-pill", text: "Personal" },
    },
    ready: `(${shows(".nav-pill.drop-over", "Personal")} && ${shows(".drag-ghost.over", "Trip to the coast")})`,
  },
  {
    // Hangar Drive keeps the notes on the person's server: "All notes" lists every note with the
    // quiet cloud mark, the open note's status line says "On your server", and Hangar Drive's sign
    // beside the look switch runs for the two notes still on their way, its bubble open.
    name: "drive",
    file: "hangar-note-drive",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click('.nav-item[data-nav="all"]'), ready: count(".note-row", 12) },
      { ready: count(".note-row-synced", 10) },
      ...openNote("Deploy steps"),
      { ready: shows(".cursor-synced", "On your server") },
      {
        run: click('.hangar-head .drive-sign[data-sign="syncing"]'),
        ready: shows(".hangar-head .drive-bubble.open", "Syncing: 2 notes"),
      },
    ],
  },
  {
    // Code blocks (ADR 0024): a TypeScript block in "API ideas" in its colors, the pointer over it
    // so its copy button shows in the top right corner.
    name: "code",
    file: "hangar-note-code",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("API ideas"),
      // The TypeScript parser comes in its own chunk: the keyword is colored once it is there.
      { ready: shows(".cm-code-block .cm-code-line span", "await") },
    ],
    hover: { selector: ".cm-code-block", index: 0 },
  },
  {
    // The note of a branch (ADR 0027): atlas-web has feature/login-form checked out, the branch
    // button beside "Today" opens the branch's note, which exists already, with its checklist.
    name: "branch",
    file: "hangar-note-branch",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".nav-item", "atlas-web"),
        ready: `(${shows(".note-row", "feature/login-form")} && ${shows(".list-branch")})`,
      },
      {
        run: click(".list-branch"),
        ready: `(${shows(".hangar-title", "feature/login-form")} && ${shows(".note-body .cm-content", "Passkey sign in")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Import from Windows Sticky Notes (ADR 0031): File > "Import from Sticky Notes ...", the
    // preview with its counts and what it leaves out. A short note stays open behind it, so no
    // half sentence of the empty pane peeks out. The folder import is the scene import-preview.
    name: "import",
    file: "hangar-note-import",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Gift ideas"),
      ...importOpen("import.stickyMenu", 18),
      { run: click(".import-problems summary"), ready: shows(".import-problems li") },
    ],
  },
  {
    // Check only (ADR 0025): "color:mint" typed into the notes area's search lists the mint notes
    // of every place, each with its project or "Private"; the weekly sync open beside them. The
    // README's search image until 0.8.0. Language neutral.
    name: "search-color",
    file: "hangar-note-search-color",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: `(() => {
          const input = ${DOC}.querySelector('input[type="search"]');
          input.focus();
          ${DOC}.execCommand("insertText", false, "color:mint");
          return true;
        })()`,
        ready: `(${shows(".note-row", "Schema changes")} && ${shows(".note-row", "Weekly sync")} && ${shows(".note-row", "Deploy steps")})`,
      },
      {
        run: click(".note-row", "Weekly sync"),
        ready: shows(".note-body .cm-content", "Walk the team"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0022, "Team level"): the team notes of all three projects at one glance, each
    // project with its heading and its notes in their colors. Not in the README: titles and times
    // alone leave most of the window empty, so the README keeps the shared notes of one project.
    name: "team",
    file: "hangar-note-team",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".level-tab.level-team"),
        ready: `(${count(".team-folder", 3)} && ${count(".team-folder .note-row", 6)})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // The settings, their section on syncing and apps: the menu beside the Hangar Drive card with
    // its status sentence and when it last synced, and the Hangar family.
    name: "settings",
    file: "hangar-note-settings",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      {
        run: click('[data-section="connections"]'),
        // Language neutral, so the scene runs with --lang as well.
        ready: shows(".drive-status-text .drive-status-when"),
      },
      {
        // To the very end of the settings, their padding below the Hangar Drive section included.
        run: `(() => {
          let box = ${DOC}.querySelector(".drive-sync");
          while (box && box.scrollHeight <= box.clientHeight) box = box.parentElement;
          if (box) box.scrollTop = box.scrollHeight;
          return true;
        })()`,
        ready: "true",
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0040): an update waits, "Update" at the right end of the sidebar's head, and
    // nowhere else. Runs with --lang and --look as well; a long word gives way to the icon.
    name: "update-button",
    file: "hangar-note-update-button",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: `(${count(".update-pill", 1)} && ${shows(".nav-head .update-pill")})` },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0040): the same in the narrowest sidebar, the app's name uncut.
    name: "update-button-slim",
    file: "hangar-note-update-button-slim",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: `(${count(".update-pill", 1)} && ${shows(".nav-head .update-pill.wordless")})` },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0040): the sidebar folded away, "Update" at the top right before the look
    // switch.
    name: "update-button-folded",
    file: "hangar-note-update-button-folded",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: `(${count(".update-pill", 1)} && ${shows(".shell-main .update-pill")})` },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0040): the colors as one row of dots, two of them chosen, the unused small.
    name: "color-dots",
    file: "hangar-note-color-dots",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".nav-color", 7) },
      { run: click('[data-nav="color:mint"]'), ready: count('.nav-color[aria-pressed="true"]', 1) },
      { run: click('[data-nav="color:sky"]'), ready: count('.nav-color[aria-pressed="true"]', 2) },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0040): the same in the narrowest sidebar, two rows of four.
    name: "color-dots-slim",
    file: "hangar-note-color-dots-slim",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".nav-color", 7) },
      { run: click('[data-nav="color:mint"]'), ready: count('.nav-color[aria-pressed="true"]', 1) },
      { run: click('[data-nav="color:sky"]'), ready: count('.nav-color[aria-pressed="true"]', 2) },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Help > "Third-party licenses" (ADR 0026): the real THIRD_PARTY_NOTICES.md (mock.ts reads it)
    // in its dialog, scrolled to the summary table, the MPL-2.0 sources and the first crates, with
    // the header that stays.
    name: "licenses",
    file: "hangar-note-licenses",
    check: true,
    maxBytes: 600 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-head .menu-button"), ready: shows(".menu-panel .menu-label", "Help") },
      {
        run: click(".menu-panel button", "Help"),
        ready: shows(".menu-panel .menu-label", "Third-party licenses"),
      },
      {
        run: click(".menu-panel button", "Third-party licenses"),
        ready: shows(".licenses-text h2", "Summary"),
      },
      // A package's reference leads to its license text far below: the heading ends up at the top
      // of the scrolling text with the focus, and nothing navigated. The picture then goes back up.
      {
        run: click(".licenses-text button.licenses-jump", "MIT 10"),
        ready: `(() => {
          const doc = ${DOC};
          const box = doc.querySelector(".licenses-text");
          const heading = doc.activeElement;
          if (heading?.tagName !== "H3" || heading.textContent !== "MIT 10") return false;
          if (!box.contains(heading) || doc.defaultView.location.hash !== "") return false;
          const offset = heading.getBoundingClientRect().top - box.getBoundingClientRect().top;
          return box.scrollTop > 1000 && offset >= 0 && offset <= 24;
        })()`,
        timeout: 5000,
      },
      {
        run: `(() => {
          const box = ${DOC}.querySelector(".licenses-text");
          const heading = [...box.querySelectorAll("h2")].find((h) => h.textContent === "Summary");
          box.scrollTop = heading.offsetTop - box.offsetTop - 8;
          return true;
        })()`,
        ready: "true",
      },
    ],
  },
  {
    // Check only (ADR 0014): Help open, "Check for updates" between "Keyboard shortcuts" and
    // "Third-party licenses" (the mock's build updates itself). Runs with --lang as well.
    name: "help-menu",
    file: "hangar-note-help-menu",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [{ ready: count(".note-row", 7) }, ...helpOpen()],
  },
  {
    // Check only (ADR 0014): Help > "Check for updates" leads into the settings, the section on
    // updates scrolled up as far as the page goes, with the focus and the check's answer in its
    // sentence (the mock finds nothing new). Runs with --lang as well.
    name: "check-updates",
    file: "hangar-note-check-updates",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...helpOpen(),
      {
        run: click(".menu-panel button", uiText("update.check")),
        ready: `(() => {
          const doc = ${DOC};
          const section = doc.querySelector(".updates");
          const sentence = section?.querySelector("[role=status]")?.textContent;
          return doc.activeElement === section && sentence === ${JSON.stringify(uiText("update.upToDate"))};
        })()`,
      },
    ],
  },
  {
    // The "Project" level for a project folder chosen in the sidebar: atlas-web marked under
    // "Project folders", the level's tab named after it and its deploy steps open.
    name: "projects",
    file: "hangar-note-projects",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".nav-item", "atlas-web"),
        ready: `(${shows('.nav-item[aria-current="page"]', "atlas-web")} && ${shows(".note-row", "Bug triage")})`,
      },
      ...openNote("Deploy steps"),
    ],
  },
  {
    // Check only (ADR 0027): atlas-web has the branch feature/login-form checked out, so a branch
    // button stands beside "Today"; pressed, the branch's note starts as a draft titled with it.
    name: "branch-draft",
    file: "hangar-note-branch-draft",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".nav-item", "atlas-web"),
        ready: `(${shows(".note-row", "Bug triage")} && ${shows(".list-branch")})`,
      },
      {
        run: click(".list-branch"),
        ready: shows(".hangar-title", "feature/login-form"),
      },
    ],
  },
  {
    // Check only (ADR 0016): the same list with one task ticked there and struck through.
    name: "tasks-tick",
    file: "hangar-note-tasks-tick",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click('.nav-item[data-nav="all"]'), ready: count(".note-row", 12) },
      { run: click('[data-focus-id="tasks"]'), ready: count(".task-group", 4) },
      { run: click(".task-box"), ready: shows(".task-item.is-done") },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only: desk sets (ADR 0048) with the line an update leaves, and its Undo.
    name: "sets",
    file: "hangar-note-sets",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".nav-head .menu-button"),
        ready: shows(".menu-panel .menu-label", uiText("menu.view")),
      },
      {
        run: click(".menu-panel button", uiText("menu.view")),
        ready: shows(".menu-panel .menu-label", uiText("sets.menu")),
      },
      {
        run: click(".menu-panel button", uiText("sets.menu")),
        ready: count(".sets-row", 2),
      },
      {
        // The line and its "Undo" must not push the rows: the trash would slide under the pointer.
        run: `(() => {
          globalThis.setsRowTop = ${DOC}.querySelector(".sets-row").getBoundingClientRect().top;
          return ${click(".sets-row-more button", uiText("sets.update"))};
        })()`,
        ready: `(${shows(".sets-dialog [role=status] button")} &&
          ${DOC}.querySelector(".sets-row").getBoundingClientRect().top === globalThis.setsRowTop)`,
      },
    ],
  },
  {
    // Check only (ADR 0033): beside an open note, three notes chosen with Ctrl+click and
    // Shift+click, each with its check mark, the selection's bar at the foot of the list, and the
    // toast with "Undo" after pinning them.
    name: "selection-toast",
    file: "hangar-note-selection-toast",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: modClick(".note-row", "API ideas"), ready: count(".note-item.selected", 1) },
      ...openNote("Release checklist"),
      { run: modClick(".note-row", "API ideas"), ready: count(".note-item.selected", 1) },
      {
        run: modClick(".note-row", "Reading list", true),
        ready: `(${count(".note-item.selected", 3)} && ${shows(".selection-bar")})`,
      },
      // A bulk action's toast with its "Undo" must stay clear of the bar and the status line.
      {
        run: click(".selection-bar button[aria-pressed]"),
        ready: shows(".notice-float .notice-text"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0055): an action on three notes that is still running, with how far it is
    // in the selection's bar. The mock never answers it.
    name: "selection-progress",
    file: "hangar-note-selection-progress",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Release checklist"),
      { run: modClick(".note-row", "API ideas"), ready: count(".note-item.selected", 1) },
      {
        run: modClick(".note-row", "Reading list", true),
        ready: `(${count(".note-item.selected", 3)} && ${shows(".selection-bar")})`,
      },
      {
        run: click(".selection-bar button[aria-pressed]"),
        ready: shows(".selection-count", "0 of 3"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  // Check only (ADR 0059): the command search over an open note, empty and with a word typed, in
  // both looks and in the smallest window (420 px).
  listScene({ name: "list-groups" }),
  listScene({ name: "list-sort", menu: true }),
  listScene({ name: "list-search", type: "is:pinned" }),
  listScene({ name: "list-save", type: "color:mint", save: true }),
  listScene({ name: "list-paper", look: "paper", menu: true }),
  listScene({ name: "list-narrow", width: 760 }),
  listScene({ name: "list-paper-phone", look: "paper", width: 420, type: "is:pinned" }),
  paletteScene({ name: "palette" }),
  paletteScene({ name: "palette-search", type: "palette.words.sky" }),
  paletteScene({ name: "palette-none", type: "qqq" }),
  paletteScene({ name: "palette-paper", look: "paper", type: "notes.toDesktop" }),
  paletteScene({ name: "palette-narrow", width: 420 }),
  {
    // Check only (ADR 0033): a phone-wide window of 360 px, where the narrow layout shows the list
    // alone and the bar wraps its actions under the count; the toast after pinning must float
    // above the taller bar, not on it.
    name: "selection-narrow",
    file: "hangar-note-selection-narrow",
    check: true,
    width: 360,
    maxBytes: 300 * KB,
    look: "hangar",
    // The sidebar is folded behind its button here, so the app counts as up with its list.
    boot: count(".note-row", 7),
    steps: [
      { ready: count(".note-row", 7) },
      { run: modClick(".note-row", "API ideas"), ready: count(".note-item.selected", 1) },
      {
        run: modClick(".note-row", "Reading list", true),
        ready: `(${count(".note-item.selected", 3)} && ${shows(".selection-bar")})`,
      },
      {
        run: click(".selection-bar button[aria-pressed]"),
        ready: shows(".notice-float .notice-text"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0055): the running action of "selection-progress" in a window of 360 px.
    name: "selection-progress-narrow",
    file: "hangar-note-selection-progress-narrow",
    check: true,
    width: 360,
    maxBytes: 300 * KB,
    look: "hangar",
    boot: count(".note-row", 7),
    steps: [
      { ready: count(".note-row", 7) },
      { run: modClick(".note-row", "API ideas"), ready: count(".note-item.selected", 1) },
      {
        run: modClick(".note-row", "Reading list", true),
        ready: `(${count(".note-item.selected", 3)} && ${shows(".selection-bar")})`,
      },
      {
        run: click(".selection-bar button[aria-pressed]"),
        ready: shows(".selection-count", "0 of 3"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0033): the same selection in the Paper look, the chosen cards marked, and
    // the toast after pinning them above the bar.
    name: "selection-paper",
    file: "hangar-note-selection-paper",
    check: true,
    maxBytes: 300 * KB,
    look: "paper",
    steps: [
      { ready: count(".card", 7) },
      { run: modClick(".card-open", "API ideas"), ready: count(".card.selected", 1) },
      {
        run: modClick(".card-open", "Reading list", true),
        ready: `(${count(".card.selected", 2)} && ${shows(".selection-bar")})`,
      },
      {
        run: click(".selection-bar button[aria-pressed]"),
        ready: shows(".notice-float .notice-text"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0016): a link to a note that does not exist, dotted, then the titles offered
    // after typing "[[" at the end of the note. The release checklist links to a note that does.
    name: "link-suggestions",
    file: "hangar-note-link-suggestions",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("API ideas"),
      { ready: shows(".cm-note-link-missing", "Webhook design") },
      {
        run: `(() => {
          const content = ${DOC}.querySelector(".note-body .cm-content");
          content.focus();
          ${DOC}.execCommand("insertText", false, "[[De");
          return true;
        })()`,
        ready: shows(".cm-tooltip-autocomplete", "Deploy steps"),
      },
      // Still open a moment later: nothing the notes area does after a keystroke closes it.
      {
        run: "window.__waited = performance.now(); true",
        ready: "performance.now() - window.__waited > 1000",
      },
      { ready: shows(".cm-tooltip-autocomplete", "Deploy steps"), timeout: 3000 },
    ],
  },
  {
    // Links to this note (ADR 0024): the project's deploy steps, linked from the release checklist
    // in "Private"; the quiet line under the text names it.
    name: "backlinks",
    file: "hangar-note-backlinks",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".nav-item", "atlas-web"),
        ready: shows(".note-row", "Deploy steps"),
      },
      ...openNote("Deploy steps"),
      { ready: shows(".note-backlinks .note-backlink", "Release checklist") },
      {
        run: `(() => { ${DOC}.querySelector(".note-backlinks").scrollIntoView({ block: "end" }); return true; })()`,
        ready: "true",
      },
    ],
  },
  {
    // Check only (ADR 0024): a TypeScript block in its colors, its copy button reached by the
    // keyboard and pressed, saying "Copied"; then the preview with its own copy button in focus.
    name: "code-copy",
    file: "hangar-note-code-copy",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("API ideas"),
      // The TypeScript parser comes in its own chunk: the keyword is colored once it is there.
      { ready: shows(".cm-code-block .cm-code-line span", "await") },
      {
        run: `(() => { ${DOC}.querySelector(".cm-code-copy").focus(); return true; })()`,
        ready: `(${DOC}.activeElement?.classList.contains("cm-code-copy") === true)`,
      },
      {
        run: `(() => { ${DOC}.activeElement.click(); return true; })()`,
        ready: shows(".cm-code-copy.cm-code-copied"),
      },
      // The same block in the preview, its copy button reached by the keyboard as well. The
      // preview's switch is the head's only toggle (language neutral, so --lang works).
      {
        run: `(() => { ${DOC}.querySelector(".hangar-head .icon-button.toggle").click(); return true; })()`,
        ready: shows(".note-preview .md-code-copy"),
      },
      {
        run: `(() => { ${DOC}.querySelector(".note-preview .md-code-copy").focus(); return true; })()`,
        ready: `(${DOC}.activeElement?.matches(".note-preview .md-code-copy") === true)`,
      },
    ],
  },
  {
    // Check only (ADR 0025): "is" typed into the notes area's search opens the list of filter
    // words under the field, the first one chosen. Language neutral (the words are English keys).
    name: "filter-suggestions",
    file: "hangar-note-filter-suggestions",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: `(() => {
          const input = ${DOC}.querySelector('input[type="search"]');
          input.focus();
          ${DOC}.execCommand("insertText", false, "is");
          return true;
        })()`,
        ready: `(${DOC}.querySelectorAll(".filter-suggestion").length === 2)`,
      },
    ],
    keys: ["ArrowDown"],
    ready: `(${DOC}.querySelectorAll('.filter-suggestion[aria-selected="true"]').length === 1)`,
  },
  {
    // Check only (ADR 0025): the same in the quick search, the list above the notes.
    name: "filter-suggestions-quick",
    file: "hangar-note-filter-suggestions-quick",
    check: true,
    maxBytes: 300 * KB,
    page: "search.html",
    look: "hangar",
    boot: SEARCH_BOOT,
    steps: [
      { ready: `(${shows(".quick-search-heading")} && ${shows(".quick-search-row")})` },
      {
        run: `(() => {
          const input = ${DOC}.querySelector(".quick-search-field input");
          input.focus();
          ${DOC}.execCommand("insertText", false, "is");
          return true;
        })()`,
        ready: `(${DOC}.querySelectorAll(".filter-suggestion").length === 2)`,
      },
    ],
    keys: ["ArrowDown"],
    ready: `(${DOC}.querySelectorAll('.filter-suggestion[aria-selected="true"]').length === 1)`,
  },
  {
    // Earlier versions (ADR 0019): the earlier versions of the release checklist from its "…" menu,
    // the newest chosen, its lines that would come back marked and the one that would go struck
    // through, with the button that brings it back. Language neutral (the mock's texts and the
    // menu item's key), so the scene runs with --lang as well.
    name: "versions",
    file: "hangar-note-versions",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Release checklist"),
      {
        run: click('.hangar-head button[aria-haspopup="menu"]:has(svg)'),
        ready: shows('.popup-menu [data-menu-key="versions"]'),
      },
      {
        run: click('.popup-menu [data-menu-key="versions"]'),
        ready: `(${count(".version-row", 3)} && ${shows(".diff-back", "Ask QA")} && ${shows(".diff-gone", "Friday")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only: the same dialog in a sticky note of its smallest size (200 x 160, bounds.rs),
    // where it must fit and scroll. The note itself waits in Hangar: its status line says so.
    name: "to-hangar-sticky",
    file: "hangar-note-to-hangar-sticky",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      {
        run: `(() => {
          const frame = document.querySelector(".window");
          frame.style.width = "200px";
          frame.style.height = "160px";
          return true;
        })()`,
        ready: `(${DOC}.documentElement.clientWidth === 200)`,
      },
      {
        run: click('.note-head button[aria-haspopup="menu"]'),
        ready: shows('.note-menu [data-menu-key="hangar"]'),
      },
      {
        run: click('.note-menu [data-menu-key="hangar"]'),
        ready: count(".to-hangar-session", 4),
      },
    ],
  },
  {
    // Check only (ADR 0043): a sticky window with three tabs.
    name: "tabs-hangar",
    file: "hangar-note-tabs-hangar",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [{ ready: count(".note-tab", 3) }],
  },
  {
    // Check only (ADR 0043): the same 200 px narrow, the keyboard focus on a tab of the full,
    // scrolled strip.
    name: "tabs-hangar-narrow",
    file: "hangar-note-tabs-hangar-narrow",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      {
        run: `(() => {
          const frame = document.querySelector(".window");
          frame.style.width = "200px";
          frame.style.height = "220px";
          return true;
        })()`,
        ready: `(${DOC}.documentElement.clientWidth === 200 && ${count(".note-tab", 3)})`,
      },
      {
        run: `(() => {
          // By the keys, so the strip scrolls as it does for a person.
          const tab = ${DOC}.querySelector('[role="tab"]');
          tab.focus({ focusVisible: true });
          const view = tab.ownerDocument.defaultView;
          tab.dispatchEvent(new view.KeyboardEvent("keydown", { key: "End", bubbles: true }));
          return true;
        })()`,
        ready: "true",
      },
    ],
  },
  {
    // Check only (ADR 0043): a sticky window with three tabs.
    name: "tabs-paper",
    file: "hangar-note-tabs-paper",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "paper",
    boot: STICKY_BOOT,
    steps: [{ ready: count(".note-tab", 3) }],
  },
  {
    // Check only (ADR 0043): the same 200 px narrow, the keyboard focus on a tab of the full,
    // scrolled strip.
    name: "tabs-paper-narrow",
    file: "hangar-note-tabs-paper-narrow",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "paper",
    boot: STICKY_BOOT,
    steps: [
      {
        run: `(() => {
          const frame = document.querySelector(".window");
          frame.style.width = "200px";
          frame.style.height = "220px";
          return true;
        })()`,
        ready: `(${DOC}.documentElement.clientWidth === 200 && ${count(".note-tab", 3)})`,
      },
      {
        run: `(() => {
          // By the keys, so the strip scrolls as it does for a person.
          const tab = ${DOC}.querySelector('[role="tab"]');
          tab.focus({ focusVisible: true });
          const view = tab.ownerDocument.defaultView;
          tab.dispatchEvent(new view.KeyboardEvent("keydown", { key: "End", bubbles: true }));
          return true;
        })()`,
        ready: "true",
      },
    ],
  },
  {
    // Check only (ADR 0043, ADR 0034): a window with tabs rolled up shows its header alone.
    name: "tabs-rolled",
    file: "hangar-note-tabs-rolled",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      { ready: count(".note-tab", 3) },
      {
        run: `(() => {
          const title = ${DOC}.querySelector(".note-head [data-tauri-drag-region]");
          title.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0, detail: 2 }));
          document.querySelector(".window").style.height = "36px";
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".note.rolled") !== null && ${DOC}.querySelector(".note-tabs").offsetHeight === 0)`,
      },
    ],
  },
  {
    // Check only: the settings' first section, with the switch and the updates.
    name: "settings-general",
    file: "hangar-note-settings-general",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      {
        run: click('[data-section="general"]'),
        ready: count("[data-section='general'][aria-selected='true']", 1),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only: the settings' section on the look of the app.
    name: "settings-appearance",
    file: "hangar-note-settings-appearance",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      { run: click('[data-section="appearance"]'), ready: count(".look-cards", 1) },
      { run: BLUR, ready: "true" },
    ],
  },
  // Check only: the notes in each color set, chosen in the settings.
  ...["paper", "sage", "blossom", "fog", "twilight", "ocean", "plum", "espresso", "midnight"]
    .concat("contrast")
    .map((name) => ({
      name: `theme-${name}`,
      file: `hangar-note-theme-${name}`,
      check: true,
      maxBytes: 300 * KB,
      look: "hangar",
      steps: [
        { ready: count(".note-row", 7) },
        {
          run: click('.nav-foot-button[data-focus-id="settings"]'),
          ready: count(".settings-tab", 6),
        },
        { run: click('[data-section="appearance"]'), ready: count("input[name='appearance']", 13) },
        {
          run: click(`input[name='appearance'][value='${name}']`),
          ready: count(`html[data-appearance='${name}']`, 1),
        },
        { run: click(".pane-head .icon-button"), ready: count(".note-row", 7) },
        { run: BLUR, ready: "true" },
      ],
    })),
  // Check only (ADR 0057): an open note with its color on head and edge, and on the whole note.
  ...tintScenes(),
  {
    // Check only: the notes list with 1 line a note, chosen in the settings.
    name: "list-lines-1",
    file: "hangar-note-list-lines-1",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      { run: click('[data-section="appearance"]'), ready: count("input[name='listLines']", 3) },
      {
        run: click("input[name='listLines'][value='1']"),
        ready: count("input[name='listLines'][value='1']:checked", 1),
      },
      { run: click(".pane-head .icon-button"), ready: count(".note-row", 7) },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only: the notes list with 3 lines a note, chosen in the settings.
    name: "list-lines-3",
    file: "hangar-note-list-lines-3",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      { run: click('[data-section="appearance"]'), ready: count("input[name='listLines']", 3) },
      {
        run: click("input[name='listLines'][value='3']"),
        ready: count("input[name='listLines'][value='3']:checked", 1),
      },
      { run: click(".pane-head .icon-button"), ready: count(".note-row", 7) },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0043): where sticky notes open, in the settings.
    name: "tabs-settings",
    file: "hangar-note-tabs-settings",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click('.nav-foot-button[data-focus-id="settings"]'),
        ready: count(".settings-tab", 6),
      },
      {
        run: click('[data-section="notes"]'),
        ready: count("input[name='openStickies']", 2),
      },
      {
        run: `(() => {
          ${DOC}.querySelector("input[name='openStickies']").closest("fieldset")
            .scrollIntoView({ block: "center" });
          return true;
        })()`,
        ready: "true",
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0018): a sticky note set to "See-through when not in use", the pointer
    // elsewhere and its window without the focus, over lines of text standing in for the window
    // behind it; it must read as faded, its own text still legible.
    name: "see-through",
    file: "hangar-note-see-through",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      {
        run: `(() => {
          const behind = document.createElement("div");
          behind.className = "behind";
          behind.textContent = "The window behind the note. ".repeat(60);
          document.body.prepend(behind);
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".note.faded") !== null)`,
      },
      // The fade waits 400 ms and takes 240 ms (styles.css, .note.faded).
      {
        run: "window.__waited = performance.now(); true",
        ready: "performance.now() - window.__waited > 900",
      },
    ],
  },
  {
    // Check only (ADR 0034): a sticky note rolled up by a double click on its header; the window
    // (the harness's frame) shrinks to the header's 36 px, the rest of the note is out of sight
    // and the header offers the way out. The harness has no window of its own to shrink, so the
    // frame is set to the height the backend gives it.
    name: "rolled-up",
    file: "hangar-note-rolled-up",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      {
        run: `(() => {
          const title = ${DOC}.querySelector(".note-head [data-tauri-drag-region]");
          title.dispatchEvent(
            new MouseEvent("mousedown", { bubbles: true, button: 0, detail: 2 }),
          );
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".note.rolled") !== null)`,
      },
      {
        run: `(() => {
          document.querySelector(".window").style.height = "36px";
          return true;
        })()`,
        ready: `(${DOC}.documentElement.clientHeight === 36 && ${shows(".note.rolled .note-head")} && ${DOC}.querySelector(".note-head").offsetHeight === 36)`,
      },
    ],
  },
  {
    // Check only (ADR 0034): the same in the paper look, whose header is 40 px otherwise; a sticky note rolled up by a double click on its header; the window
    // (the harness's frame) shrinks to the header's 36 px, the rest of the note is out of sight
    // and the header offers the way out. The harness has no window of its own to shrink, so the
    // frame is set to the height the backend gives it.
    name: "rolled-up-paper",
    file: "hangar-note-rolled-up-paper",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "paper",
    boot: STICKY_BOOT,
    steps: [
      {
        run: `(() => {
          const title = ${DOC}.querySelector(".note-head [data-tauri-drag-region]");
          title.dispatchEvent(
            new MouseEvent("mousedown", { bubbles: true, button: 0, detail: 2 }),
          );
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".note.rolled") !== null)`,
      },
      {
        run: `(() => {
          document.querySelector(".window").style.height = "36px";
          return true;
        })()`,
        ready: `(${DOC}.documentElement.clientHeight === 36 && ${shows(".note.rolled .note-head")} && ${DOC}.querySelector(".note-head").offsetHeight === 36)`,
      },
    ],
  },
  {
    // Check only (ADR 0028): atlas-web's sticky note with its menu open, "Show only with the active
    // project" ticked below the see-through switch. Language neutral (the one ticked item).
    name: "project-sticky",
    file: "hangar-note-project-sticky",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: PROJECT_STICKY_BOOT,
    steps: [
      {
        run: click('.note-head button[aria-haspopup="menu"]'),
        ready: count('.note-menu [role="menuitemcheckbox"][aria-checked="true"]', 1),
      },
      {
        run: "window.__waited = performance.now(); true",
        ready: "performance.now() - window.__waited > 300",
      },
    ],
  },
  {
    // Check only (ADR 0028): another project is active in Hangar, so atlas-web's "Deploy steps"
    // is hidden on the desktop: its row's desktop mark says so in its tooltip, and the open note
    // reads "On the desktop, hidden right now" with the way back. Needs en.
    name: "project-hidden",
    file: "hangar-note-project-hidden",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click('.nav-item[data-nav="all"]'), ready: count(".note-row", 12) },
      {
        run: click(".note-row", "Deploy steps"),
        ready: shows(".on-desktop-title", "On the desktop, hidden right now"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0021 and 0022, "Sticky notes and sending"): a shared note of atlas-web on
    // the desktop, its text in its own color with the "Shared" badge in the header and the
    // formatting bar while it is written.
    name: "shared-sticky",
    file: "hangar-note-shared-sticky",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html?window=shared-note-0",
    look: "hangar",
    boot: SHARED_STICKY_BOOT,
    steps: [
      {
        run: `(() => { ${DOC}.querySelector(".shared-sticky .cm-content").focus(); return true; })()`,
        ready: shows(".shared-sticky .format-bar"),
      },
    ],
  },
  {
    // Check only: the same shared sticky note while its vault is locked on this computer (a
    // start before the notes area opened it): one calm line instead of the text, no "Enter code".
    name: "shared-sticky-locked",
    file: "hangar-note-shared-sticky-locked",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html?window=shared-note-0",
    look: "hangar",
    boot: SHARED_STICKY_BOOT,
    steps: [{ ready: shows(".shared-sticky-line") }],
  },
  {
    // Check only (ADR 0002, condition 1): a team's note still sealed with an old key on the
    // desktop; "Send to Hangar" asks Hangar's question first, the focus on "Cancel".
    name: "shared-sticky-old-key",
    file: "hangar-note-shared-sticky-old-key",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html?window=shared-note-0",
    look: "hangar",
    boot: SHARED_STICKY_BOOT,
    steps: [
      { ready: shows(".shared-sticky .shared-old-key-line") },
      {
        run: click('.note-head button[aria-haspopup="menu"]'),
        ready: shows('.note-menu [data-menu-key="hangar"]'),
      },
      {
        run: click('.note-menu [data-menu-key="hangar"]'),
        ready: `(${DOC}.activeElement?.closest("[role=alertdialog]") != null)`,
      },
    ],
  },
  {
    // Check only (ADR 0021): atlas-web is a Git repository without shared notes. The group under
    // its notes offers to share them; the setup dialog shows the code once in its 8 groups, with
    // "I saved the code" ticked, so "Turn on" can be pressed. Language neutral (selectors only).
    name: "shared-setup",
    file: "hangar-note-shared-setup",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".shared-line .secondary-button") },
      {
        run: click(".shared-line .secondary-button"),
        ready: shows(".shared-dialog .primary-button"),
      },
      {
        run: click(".shared-dialog .shared-dialog-actions .primary-button"),
        ready: count(".shared-code-group", 8),
      },
      {
        run: click(".shared-confirm input"),
        ready: `(${DOC}.querySelector(".shared-dialog-actions .primary-button")?.disabled === false)`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0021): the shared notes of atlas-web are locked on this computer: one calm
    // line under its notes with "Enter code".
    name: "shared-locked",
    file: "hangar-note-shared-locked",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".shared-line .secondary-button") },
      ...openNote("Deploy steps"),
    ],
  },
  {
    // Check only (ADR 0021): atlas-web holds other shared notes than the confirmed ones: one calm
    // line with "Use these notes".
    name: "shared-changed",
    file: "hangar-note-shared-changed",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".shared-line .secondary-button") },
      ...openNote("Deploy steps"),
    ],
  },
  {
    // Check only (ADR 0021): the question after "Use these notes": who can read along.
    name: "shared-accept",
    file: "hangar-note-shared-accept",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".shared-line .secondary-button") },
      { run: click(".shared-line .secondary-button"), ready: shows(".shared-dialog-actions") },
    ],
  },
  {
    // Check only (ADR 0021): the unlock dialog after a code with a typo: the answer is a calm line
    // below the field, not an error.
    name: "shared-unlock",
    file: "hangar-note-shared-unlock",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".shared-line .secondary-button") },
      { run: click(".shared-line .secondary-button"), ready: shows(".shared-code-input") },
      {
        run: `(() => {
          const input = ${DOC}.querySelector(".shared-code-input");
          input.focus();
          ${DOC}.execCommand("insertText", false, "N7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV-1YSX");
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".shared-code-input")?.value.length > 30)`,
      },
      {
        run: click('.shared-dialog button[type="submit"]'),
        ready: `(${DOC}.querySelector(".shared-dialog-note")?.textContent.trim() !== "")`,
      },
    ],
  },
  {
    // Check only (ADR 0021): one shared note on its own page, its text in the editor.
    name: "shared-page",
    file: "hangar-note-shared-page",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      {
        run: click(".shared-list .note-row", "Architecture decisions"),
        ready: shows(".shared-page .cm-content", "Rendering"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0021, "Search and colors"): the shared notes of atlas-web open, each in its
    // own color; then "release" typed into the notes area's search: no private hit, the "Shared"
    // group with the hit, its project and its excerpt. Language neutral (the mock's titles).
    name: "shared-search",
    file: "hangar-note-shared-search",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      {
        run: `(() => {
          const input = ${DOC}.querySelector('input[type="search"]');
          input.focus();
          ${DOC}.execCommand("insertText", false, "release");
          return true;
        })()`,
        ready: shows(".shared-group .note-row-project", "atlas-web"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0025): "color:sky in:private" typed into the notes area's search: filters
    // alone list the private sky note "API ideas", the lemon "Release checklist" not, and the field
    // names the filters in its tooltip. Language neutral (the English keys work in every language).
    name: "search-filters",
    file: "hangar-note-search-filters",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: `(() => {
          const input = ${DOC}.querySelector('input[type="search"]');
          input.focus();
          ${DOC}.execCommand("insertText", false, "color:sky in:private");
          return true;
        })()`,
        ready: `(${shows(".note-row", "API ideas")} && !${shows(".note-row", "Release checklist")} && ${DOC}.querySelector('input[type="search"]').title.includes("color:"))`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (Hangar's ADR 0036): a team's shared notes open through Hangar while its key is
    // renewed: the rows as a solo vault's, "Onboarding" marked as sealed with an old key, and the
    // quiet line that saving is paused; a private note open beside them.
    name: "shared-team",
    file: "hangar-note-shared-team",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      { ready: shows(".shared-old-key") },
      { ready: shows(".shared-hints") },
      ...openNote("Deploy steps"),
    ],
  },
  {
    // Check only (Hangar's ADR 0036): the team note with an old key on its page: the quiet line
    // above its text, then the question "Move to this computer" asks first.
    name: "shared-team-page",
    file: "hangar-note-shared-team-page",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      {
        run: click(".shared-list .note-row", "Onboarding"),
        ready: shows(".shared-page .shared-old-key-line"),
      },
      {
        run: click('.shared-page .pane-head button[aria-haspopup="menu"][aria-expanded]'),
        ready: shows('[data-menu-key="moveOut"]'),
      },
      { run: click('[data-menu-key="moveOut"]'), ready: shows(".shared-ask") },
    ],
  },
  {
    // Check only (ADR 0023): the earlier versions of a shared note from its page's "…" menu: the
    // rows with their lines, the newest chosen, the lines that would come back marked and the
    // button that brings it back. Language neutral (the mock's texts and the menu item's key).
    name: "shared-versions",
    file: "hangar-note-shared-versions",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      {
        run: click(".shared-list .note-row", "Architecture decisions"),
        ready: shows(".shared-page .cm-content", "Rendering"),
      },
      {
        run: click('.shared-page .pane-head button[aria-haspopup="menu"][aria-expanded]'),
        ready: shows('.popup-menu [data-menu-key="versions"]'),
      },
      {
        run: click('.popup-menu [data-menu-key="versions"]'),
        ready: `(${count(".version-row", 2)} && ${shows(".diff-back", "Move the fonts")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0023): a team note's earlier versions: rows without a line, the newest one
    // marked by Hangar as sealed with an old key, shown with its mark and without the button.
    name: "shared-versions-team",
    file: "hangar-note-shared-versions-team",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: count(".shared-list .note-row", 3) },
      {
        run: click(".shared-list .note-row", "Architecture decisions"),
        ready: shows(".shared-page .cm-content", "Rendering"),
      },
      {
        run: click('.shared-page .pane-head button[aria-haspopup="menu"][aria-expanded]'),
        ready: shows('.popup-menu [data-menu-key="versions"]'),
      },
      {
        run: click('.popup-menu [data-menu-key="versions"]'),
        ready: `(${count(".version-row", 2)} && ${shows(".versions-preview .shared-old-key-line")})`,
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (Hangar's ADR 0036): a team's shared notes while Hangar is not running: one calm
    // line under the project's notes, without a button.
    name: "shared-team-off",
    file: "hangar-note-shared-team-off",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click(".nav-item", "atlas-web"), ready: shows(".shared-line p") },
      ...openNote("Deploy steps"),
    ],
  },
  {
    // Check only (ADR 0022, "Team level"): the Team level as the overview of the team notes:
    // atlas-api while Hangar is not running (its calm line), atlas-web open with its three notes,
    // "Onboarding" marked as sealed with an old key.
    name: "team-level",
    file: "hangar-note-team-level",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      {
        run: click(".level-tab.level-team"),
        ready: `(${count(".team-folder", 2)} && ${count(".team-folder .note-row", 3)})`,
      },
      { ready: shows(".team-folder .shared-old-key") },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only (ADR 0029, "Import notes"): File > "Import notes ..." with the folder the mock's
    // dialog "chose": the preview with its counts, the target level and the files left out.
    name: "import-preview",
    file: "hangar-note-import-preview",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...importOpen(),
      { run: click(".import-problems summary"), ready: shows(".import-problems li") },
    ],
  },
  {
    // Check only (ADR 0029): the same import run, its result with the notes made and the problems.
    name: "import-result",
    file: "hangar-note-import-result",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...importOpen(),
      {
        run: click(".import-actions .primary-button"),
        ready: shows(".import-dialog .import-lead", uiText("import.done", { count: 41 })),
      },
      { run: click(".import-problems summary"), ready: shows(".import-problems li") },
    ],
  },
  {
    // Check only (ADR 0029): the run under way (the mock's run never ends): the progress, "Cancel"
    // as the only button, no close button.
    name: "import-running",
    file: "hangar-note-import-running",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...importOpen(),
      {
        run: click(".import-actions .primary-button"),
        ready: `(${shows(".import-dialog .import-progress progress")} && ${DOC}.querySelectorAll(".import-dialog button").length === 1)`,
      },
    ],
  },
  {
    // Check only (ADR 0029): nothing written anywhere yet (the mock lists no notes), the quiet
    // offer to import a folder under "New note". Language neutral.
    name: "import-empty",
    file: "hangar-note-import-empty",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    boot: `(${DOC}.querySelector(".nav .brand-version") !== null && ${DOC}.querySelector(".import-hint") !== null)`,
    steps: [],
  },
  {
    // Check only (ADR 0037): the release checklist as it goes to paper, in print media. The
    // browser's dialog is replaced by nothing, so the sheet stays (no afterprint); Ctrl+P is
    // pressed in the window as a person would. Light in both schemes, nothing of the app around.
    name: "print",
    file: "hangar-note-print",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    media: "print",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Release checklist"),
      {
        run: `(() => {
          const win = ${DOC}.defaultView;
          win.print = () => undefined;
          win.dispatchEvent(new win.KeyboardEvent("keydown", { key: "p", code: "KeyP", ctrlKey: true, bubbles: true, cancelable: true }));
          return true;
        })()`,
        ready: shows(".print-sheet .md-task"),
      },
    ],
  },
  {
    // Check only (ADR 0040): the marks of the Markdown show in the line being edited alone, here
    // the link in the third point; bullets are dots, inline code is tinted.
    name: "marks",
    file: "hangar-note-marks",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("API ideas"),
      {
        run: `(() => { ${DOC}.querySelector(".note-body .cm-content").focus(); return true; })()`,
        ready: "true",
      },
    ],
    // From the end of the text over the code block to the list.
    keys: Array(15).fill("ArrowUp"),
    ready: `(${shows(".cm-activeLine, .cm-line", "[[Webhook design]]")} && ${count(".cm-bullet", 4)})`,
  },
  {
    // Check only (ADR 0040): the same in a sticky note, whose fixed buttons are away meanwhile.
    name: "format-bar-sticky",
    file: "hangar-note-format-bar-sticky",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    boot: STICKY_BOOT,
    look: "hangar",
    steps: [
      {
        run: `(() => { ${DOC}.querySelector(".note .cm-content").focus(); return true; })()`,
        ready: count(".format-bar button", 5),
      },
    ],
    keys: ["ArrowUp", "End", "Shift+Home"],
    ready: `(${shows(".cm-format-bar:not([hidden])")} && !${shows(".format-bar button")})`,
  },
  {
    // Check only: the same note in the preview.
    name: "images-preview",
    file: "hangar-note-images-preview",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      {
        run: `(() => { ${DOC}.querySelector(".hangar-head .icon-button.toggle").click(); return true; })()`,
        ready: `(${count(".note-preview .note-image img", 1)} && ${shows(".note-preview .note-image-missing")})`,
      },
    ],
  },
  {
    // Check only (ADR 0051): the two buttons at an image the pointer rests on.
    name: "images-text",
    file: "hangar-note-images-text",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      // Not openNote: the Paper look opens a note on a card without a title in its head.
      {
        run: click(".note-row", "Weekly sync"),
        ready: shows(".note-body .cm-content", "Weekly sync"),
      },
      { ready: `(${DOC}.querySelector(".cm-image-text") !== null)` },
    ],
    hover: { selector: ".cm-note-image img", index: 0 },
  },
  {
    // Check only (ADR 0052): the programs offered in a sticky note's menu.
    name: "program-menu",
    file: "hangar-note-program-menu",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      {
        run: click('.note-head button[aria-haspopup="menu"]'),
        ready: shows(".note-menu"),
      },
      {
        run: click('.note-menu [aria-expanded="false"]'),
        ready: count('.menu-programs [role="menuitemradio"]', 4),
      },
      {
        run: `(() => { ${DOC}.querySelector(".menu-programs").scrollIntoView({ block: "end" }); return true; })()`,
        ready: "true",
      },
    ],
  },
  {
    // Check only (ADR 0052): a sticky note hidden because another program is in front.
    name: "program-hidden",
    file: "hangar-note-program-hidden",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      { run: click('.nav-item[data-nav="all"]'), ready: count(".note-row", 12) },
      {
        run: click(".note-row", "Deploy steps"),
        ready: shows(".on-desktop-title", "excel"),
      },
      { run: BLUR, ready: "true" },
    ],
  },
  {
    // Check only: an image in a sticky note, and one pasted into it.
    name: "images-sticky",
    file: "hangar-note-images-sticky",
    check: true,
    maxBytes: 300 * KB,
    page: "sticky.html",
    look: "hangar",
    boot: STICKY_BOOT,
    steps: [
      { ready: count(".cm-note-image img", 1) },
      { run: PASTE_IMAGE, ready: count(".cm-note-image img", 2) },
    ],
  },
  {
    // Check only: the note with its image on paper; the dialog opens once the image stands.
    name: "images-print",
    file: "hangar-note-images-print",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    media: "print",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      {
        run: `(() => {
          const win = ${DOC}.defaultView;
          win.print = () => undefined;
          win.dispatchEvent(new win.KeyboardEvent("keydown", { key: "p", code: "KeyP", ctrlKey: true, bubbles: true, cancelable: true }));
          return true;
        })()`,
        ready: `(${DOC}.querySelector(".print-sheet .note-image img")?.complete === true)`,
      },
    ],
  },
  {
    // Check only (ADR 0038): a note with an image, one that is gone and a link in a code block;
    // then an image pasted at the end of the text.
    name: "images-paste",
    file: "hangar-note-images-paste",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      { ready: `(${count(".cm-note-image img", 1)} && ${shows(".note-image-missing")})` },
      { run: PASTE_IMAGE, ready: count(".cm-note-image img", 2) },
    ],
  },
  {
    // Check only (ADR 0038): an image in a chosen width, with the pointer over it: the handle for its
    // size stands in the lower right corner.
    name: "images-size",
    file: "hangar-note-images-size",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("Weekly sync"),
      { ready: count(".cm-image-handle", 1) },
    ],
    hover: { selector: ".cm-note-image img", index: 0 },
  },
  {
    // Check only (ADR 0040): the bar over the words selected with Shift and the arrow keys; the line is a
    // bullet, so that button is pressed.
    name: "format-bar-list",
    file: "hangar-note-format-bar-list",
    check: true,
    maxBytes: 300 * KB,
    look: "hangar",
    steps: [
      { ready: count(".note-row", 7) },
      ...openNote("API ideas"),
      {
        run: `(() => { ${DOC}.querySelector(".note-body .cm-content").focus(); return true; })()`,
        ready: "true",
      },
    ],
    // From the end of the text over the code block to the list, then the line up to its start.
    keys: [...Array(15).fill("ArrowUp"), "End", "Shift+Home"],
    ready: shows('.cm-format-bar:not([hidden]) [data-format="bullet"][aria-pressed="true"]'),
  },
];
SCENES.push(...sectionScenes());

/**
 * Check scenes of the notes side by side (ADR 0071). They begin as a restart does, from what the
 * window kept.
 */
function paneScenes() {
  const NOTES = {
    checklist: ["a1b2c3d4e5f6", "Release checklist"],
    sync: ["c3d4e5f6a1b2", "Weekly sync"],
    ideas: ["b2c3d4e5f6a1", "API ideas"],
    snippets: ["f6a1b2c3d4e5", "Shell snippets"],
  };
  const scene = (name, layout, names, more = {}) => ({
    name: `panes-${name}`,
    file: `notizen-nebeneinander-${name}`,
    maxBytes: 900 * KB,
    look: "hangar",
    check: true,
    storage: keptPanes(
      layout,
      names.map((each) => (each === null ? null : NOTES[each][0])),
    ),
    steps: [
      ...names
        .filter((each) => each !== null)
        .map((each) => ({ ready: shows(".note-pane .cm-content", NOTES[each][1]) })),
      { run: BLUR, ready: "true" },
      ...(more.then ?? []),
    ],
    ...more,
  });
  const all = ["checklist", "sync", "ideas", "snippets"];
  const pick = {
    run: click(".note-pane[data-active] .layout-button"),
    ready: count(".snap-bar .snap-thumb", 6),
  };
  const large = {
    run: click(".note-pane[data-active] .pane-large"),
    ready: count(".note-pane.behind", 1),
  };
  const row = { selector: ".note-row", text: "Reading list" };
  return [
    scene("eins", "single", ["checklist"], {
      storage: {},
      steps: openNote(NOTES.checklist[1]),
    }),
    scene("zwei", "pair", all.slice(0, 2)),
    scene("drei", "triple", all.slice(0, 3)),
    scene("vier", "quad", all),
    scene("untereinander", "rows", all.slice(0, 2)),
    scene("leer", "pair", ["checklist", null]),
    scene("ziehen", "pair", all.slice(0, 2), {
      drag: { from: row, to: { selector: '[data-pane="1"] .note-body', text: "" } },
    }),
    scene("auswahl", "pair", all.slice(0, 2), { then: [pick] }),
    scene("gross-gemacht", "quad", all, { then: [large] }),
    scene("schmal", "triple", all.slice(0, 3), { width: 900 }),
    scene("schmal-zwei", "pair", all.slice(0, 2), { width: 1060 }),
    scene("menue", "pair", all.slice(0, 2), {
      then: [
        { run: click(".menu-button"), ready: shows(".menu-panel") },
        { run: click(".menu-item", uiText("menu.view")), ready: count(".menu-picture", 6) },
      ],
    }),
    scene("fokus", "pair", all.slice(0, 2), { keys: ["F11"] }),
  ];
}

SCENES.push(...paneScenes());

function freePort() {
  return new Promise((resolve, reject) => {
    const server = createNetServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

/**
 * The entries of the clone's `.git/info/exclude` as Vite deny globs: files a clone keeps out of
 * Git stay out of the server too, without naming them here. Every entry is matched at any depth
 * (`**` prefix), which only widens what is denied and needs no escaping of the clone's path.
 * Without the file (a worktree, a fresh clone) nothing is added.
 */
function locallyExcludedGlobs(text) {
  const globs = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith("#") || line.startsWith("!")) continue;
    const name = line.replace(/^\/+/, "").replace(/\/+$/, "");
    if (name) globs.push(`**/${name}`, `**/${name}/**`);
  }
  return globs;
}

function readLocalExcludes() {
  try {
    return readFileSync(path.join(REPO, ".git", "info", "exclude"), "utf8");
  } catch {
    return "";
  }
}

/** The app's own version comes from package.json; the harness serves it with the build number. */
function shownVersion(version) {
  const manifest = path.join(REPO, "package.json");
  return {
    name: "readme-shots-version",
    enforce: "pre",
    transform(code, id) {
      if (path.resolve(id.split("?")[0]) !== manifest) return null;
      return { code: JSON.stringify({ ...JSON.parse(code), version }), map: null };
    },
  };
}

async function startVite(version) {
  const port = await freePort();
  const server = await createServer({
    configFile: false,
    root: HERE,
    plugins: [shownVersion(version), react()],
    cacheDir: path.join(WORK, "vite-cache"),
    clearScreen: false,
    logLevel: "warn",
    server: {
      host: "127.0.0.1",
      port,
      strictPort: true,
      hmr: false,
      watch: null,
      fs: {
        allow: [REPO],
        // Every local process can reach this server while it runs, so the repository's private
        // and local-only files stay out of it. Setting `deny` replaces Vite's list, so its
        // defaults are repeated first.
        deny: [
          ".env",
          ".env.*",
          "*.{crt,pem,key,p12,pfx,cer,der}",
          ".npmrc",
          ".yarnrc.yml",
          "**/.git/**",
          "**/.claude/**",
          "**/private/**",
          "**/.hangar-drive/**",
          "**/.hangar/**",
          "CLAUDE.md",
          "AGENTS.md",
          ".aider*",
          ...locallyExcludedGlobs(readLocalExcludes()),
        ],
      },
    },
  });
  await server.listen();
  return { server, url: `http://127.0.0.1:${port}/` };
}

/**
 * Stops every CSS animation on a fixed frame, in the page and in the sticky note's frame: finite
 * ones (a menu opening) at their end, endless ones (the caret) halfway through their cycle.
 */
const FREEZE_ANIMATIONS = `(() => {
  const docs = [document, document.querySelector("iframe")?.contentDocument].filter(Boolean);
  for (const doc of docs) {
    for (const animation of doc.getAnimations()) {
      const timing = animation.effect?.getComputedTiming();
      const duration = typeof timing?.duration === "number" ? timing.duration : 0;
      if (timing?.iterations !== Infinity) {
        animation.finish();
        continue;
      }
      animation.pause();
      animation.currentTime = duration * 0.5;
    }
  }
  return true;
})()`;

/** The version in the sidebar header must stand whole, not cut off with an ellipsis. */
const VERSION_CUT = `(() => {
  const element = ${DOC}.querySelector(".brand-version");
  return element === null ? 0 : element.scrollWidth - element.clientWidth;
})()`;

/**
 * The part of the window from the left edge of `selector` to the window's right edge, in the
 * window's proportions and enlarged to the full image size, so a small control reads well.
 */
async function closeUp(page, selector) {
  const left = await page.evaluate(
    `(${DOC}.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect().left ?? null)`,
  );
  if (left === null) throw new Error(`No ${selector} for the close-up.`);
  const width = WIDTH - Math.round(left);
  const scale = WIDTH / width;
  return { x: WIDTH - width, y: 0, width, height: HEIGHT / scale, scale };
}

/** Presses one key into whatever has the focus: CDP key names ("ArrowDown", "Shift+Home"). */
async function press(page, chord) {
  const shift = chord.startsWith("Shift+");
  const key = shift ? chord.slice("Shift+".length) : chord;
  const codes = {
    ArrowDown: 40,
    ArrowLeft: 37,
    ArrowRight: 39,
    ArrowUp: 38,
    End: 35,
    F11: 122,
    Home: 36,
  };
  const base = { key, code: key, windowsVirtualKeyCode: codes[key] ?? 0, modifiers: shift ? 8 : 0 };
  await page.send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...base });
  await page.send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  await sleep(80);
}

/** The middle of the first element matching `selector` whose text contains `text`. */
async function centerOf(page, { selector, text }) {
  const point = await page.evaluate(`(() => {
    const all = [...${DOC}.querySelectorAll(${JSON.stringify(selector)})];
    const target = all.find((el) => el.textContent.includes(${JSON.stringify(text)}));
    if (!target) return null;
    const box = target.getBoundingClientRect();
    return { x: Math.round(box.left + box.width / 2), y: Math.round(box.top + box.height / 2) };
  })()`);
  if (point === null) throw new Error(`Nothing at ${selector} ${text}`);
  return point;
}

/**
 * Presses the left mouse button on `from` and moves the pointer onto `to` in small steps, as a
 * hand would, without letting go: the drag stays open for the screenshot.
 */
async function dragOnto(page, { from, to }) {
  const start = await centerOf(page, from);
  const end = await centerOf(page, to);
  const mouse = (type, at, extra = {}) =>
    page.send("Input.dispatchMouseEvent", { type, x: at.x, y: at.y, ...extra });
  await mouse("mouseMoved", start);
  await mouse("mousePressed", start, { button: "left", buttons: 1, clickCount: 1 });
  const steps = 12;
  for (let i = 1; i <= steps; i += 1) {
    const at = {
      x: Math.round(start.x + ((end.x - start.x) * i) / steps),
      y: Math.round(start.y + ((end.y - start.y) * i) / steps),
    };
    await mouse("mouseMoved", at, { button: "left", buttons: 1 });
    await sleep(30);
  }
}

/**
 * Loads one scene in one color scheme and returns the raw screenshot. `look`: the look instead of
 * the scene's own, `lang`: the app's language, each `null` for the default.
 */
async function render(page, url, scene, scheme, { look, lang }) {
  const zoom = scene.zoom ?? 1;
  const view = { width: Math.ceil(WIDTH / zoom), height: Math.ceil(HEIGHT / zoom) };
  await page.send("Emulation.setDeviceMetricsOverride", {
    width: view.width,
    height: view.height,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await page.send("Emulation.setFocusEmulationEnabled", { enabled: true });
  await page.send("Emulation.setTimezoneOverride", { timezoneId: "UTC" }).catch(() => undefined);
  await page.send("Emulation.setLocaleOverride", { locale: "en-US" }).catch(() => undefined);
  await page.send("Emulation.setEmulatedMedia", {
    features: [
      { name: "prefers-color-scheme", value: scheme },
      { name: "prefers-reduced-motion", value: "no-preference" },
    ],
  });

  // First load only to reach the origin's storage, then start the app with the scene's choices.
  await page.goto(url);
  if ((await page.evaluate("document.title")) !== TITLE) {
    throw new Error(`${url} does not serve the screenshot harness.`);
  }
  const storage = {
    "readmeShots.scene": JSON.stringify(scene.name),
    "readmeShots.look": JSON.stringify(look ?? scene.look ?? "hangar"),
    "readmeShots.language": JSON.stringify(lang ?? "en"),
    ...scene.storage,
  };
  await page.evaluate(`(() => {
    localStorage.clear();
    for (const [key, value] of Object.entries(${JSON.stringify(storage)})) localStorage.setItem(key, value);
    return true;
  })()`);
  await page.goto(new URL(scene.page ?? "index.html", url).href);

  await waitFor(() => page.evaluate(scene.boot ?? HUB_BOOT), { what: "the started app" });
  await page.evaluate(`${DOC}.fonts.ready.then(() => true)`);
  const cut = await page.evaluate(VERSION_CUT);
  if (cut > 0) throw new Error(`The version is cut off in the sidebar header by ${cut} px.`);
  for (const [index, step] of scene.steps.entries()) {
    if (step.run) await page.evaluate(step.run);
    await waitFor(() => page.evaluate(step.ready), {
      timeout: step.timeout ?? 20_000,
      what: `step ${index + 1} of the scene ${scene.name}`,
    });
  }
  for (const key of scene.keys ?? []) await press(page, key);
  if (scene.drag) await dragOnto(page, scene.drag);
  // A print check (ADR 0037): the page as the print dialog lays it out, in the same scheme.
  if (scene.media) {
    await page.send("Emulation.setEmulatedMedia", {
      media: scene.media,
      features: [
        { name: "prefers-color-scheme", value: scheme },
        { name: "prefers-reduced-motion", value: "no-preference" },
      ],
    });
  }
  if (scene.ready) {
    await waitFor(() => page.evaluate(scene.ready), { what: `the end of the scene ${scene.name}` });
  }
  // Let the editor settle, then move the pointer away (unless a drag holds it) or onto the scene's
  // element, stop the clock and freeze every animation on a fixed frame.
  await sleep(600);
  if (!scene.drag) {
    await page.send("Input.dispatchMouseEvent", {
      type: "mouseMoved",
      x: view.width - 2,
      y: view.height - 2,
    });
  }
  if (scene.hover) {
    const { selector, index } = scene.hover;
    const point = await page.evaluate(`(() => {
      const target = ${DOC}.querySelectorAll(${JSON.stringify(selector)})[${index}];
      if (!target) return null;
      const box = target.getBoundingClientRect();
      // A sticky note stands in a frame of its own somewhere in the page, enlarged there.
      const frame = target.ownerDocument.defaultView.frameElement;
      const at = frame?.getBoundingClientRect() ?? { left: 0, top: 0 };
      const scale = frame ? at.width / frame.offsetWidth : 1;
      return {
        x: Math.round(at.left + ((frame?.clientLeft ?? 0) + box.left + box.width / 2) * scale),
        y: Math.round(at.top + ((frame?.clientTop ?? 0) + box.top + box.height / 2) * scale),
      };
    })()`);
    if (point === null) throw new Error(`Nothing to point at: ${selector} #${index}`);
    // A mouse comes along a way: a sticky note tells a movement from a jump (stickyCalm.ts).
    for (const x of [point.x - 12, point.x]) {
      await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y: point.y });
    }
  }
  const frozen = `(() => {
    for (const win of [window, document.querySelector("iframe")?.contentWindow].filter(Boolean)) {
      if (win.__readmeShots) win.__readmeShots.freeze = true;
    }
    return true;
  })()`;
  await page.evaluate(frozen);
  await sleep(400);
  await page.evaluate(FREEZE_ANIMATIONS);
  await sleep(200);
  if (scene.closeUp) return page.screenshot(await closeUp(page, scene.closeUp));
  if (zoom === 1) return page.screenshot();
  return page.screenshot({
    x: 0,
    y: 0,
    width: WIDTH / zoom,
    height: HEIGHT / zoom,
    scale: zoom,
  });
}

const USAGE =
  "Usage: run.mjs [--scene <name>]... [--build <number>] [--look hangar|paper] [--width <px>] [--lang <code>] [--out <dir>]";

/**
 * The options: scene names from `--scene a --scene b` or `--scene a,b` (every scene without
 * one), `--look`, `--width`, `--lang`, `--out` and `--build` (see the head of this file).
 */
function options(argv) {
  const names = [];
  let look = null;
  let width = README_WIDTH;
  let out = null;
  let lang = null;
  let build = null;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    const [flag, inline] = arg.includes("=") ? arg.split(/=(.*)/s) : [arg, undefined];
    const value = () => inline ?? argv[(i += 1)] ?? "";
    if (flag === "--scene") names.push(...value().split(","));
    else if (flag === "--look") look = value();
    else if (flag === "--build") build = value();
    else if (flag === "--width") width = Number(value());
    else if (flag === "--out") out = path.resolve(REPO, value());
    else if (flag === "--lang") lang = value();
    else throw new Error(`Unknown argument ${arg}. ${USAGE}`);
  }
  if (build !== null && !/^[1-9]\d*$/.test(build)) {
    throw new Error(`--build must be a whole number from 1. ${USAGE}`);
  }
  if (look !== null && look !== "hangar" && look !== "paper") {
    throw new Error(`Unknown look ${look}. ${USAGE}`);
  }
  if (!Number.isInteger(width) || width < MIN_WIDTH || width > MAX_WIDTH) {
    throw new Error(
      `The width must be a whole number of px from ${MIN_WIDTH} to ${MAX_WIDTH}. ${USAGE}`,
    );
  }
  if (lang !== null && !LANGUAGES.includes(lang)) {
    throw new Error(`Unknown language ${lang}. Known: ${LANGUAGES.join(", ")}.`);
  }
  if (out !== null && !out.startsWith(CHECK_ROOT + path.sep)) {
    throw new Error(`--out must be a folder under tests/.tmp. ${USAGE}`);
  }
  // The work folder is removed at the end, and the images with it.
  if (out !== null && (out === WORK || out.startsWith(WORK + path.sep))) {
    throw new Error(`--out must not be inside ${path.relative(REPO, WORK)}. ${USAGE}`);
  }
  // The README's images keep their own size, looks and language.
  if (out === null && (look !== null || width !== README_WIDTH || lang !== null)) {
    throw new Error(`--look, --width and --lang only together with --out. ${USAGE}`);
  }
  const known = SCENES.map((scene) => scene.name);
  const unknown = names.filter((name) => !known.includes(name));
  if (unknown.length > 0) {
    throw new Error(`Unknown scene ${unknown.join(", ")}. Known: ${known.join(", ")}.`);
  }
  const scenes =
    names.length === 0
      ? SCENES.filter((scene) => scene.check !== true)
      : SCENES.filter((scene) => names.includes(scene.name));
  // A check scene is no README image: it never writes into docs/images.
  if (out === null && scenes.some((scene) => scene.check === true)) {
    throw new Error(`The check scenes only together with --out. ${USAGE}`);
  }
  return { scenes, look, width, lang, out, build };
}

function removeWork() {
  try {
    rmSync(WORK, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  } catch (error) {
    console.warn(`Could not remove ${WORK}: ${error instanceof Error ? error.message : error}`);
  }
}

async function main() {
  const { scenes, look, width, lang, out, build } = options(process.argv.slice(2));
  WIDTH = width;
  const OUT_DIR = out ?? DOCS_IMAGES;
  const manifest = JSON.parse(readFileSync(path.join(REPO, "package.json"), "utf8"));
  // The release commit's files carry their build number already; before that it is the number of
  // the commit that will hold these images, the last one before the build (ADR 0003).
  const [base, built] = manifest.version.split("+");
  const commits = () =>
    Number(execFileSync("git", ["rev-list", "--count", "HEAD"], { cwd: REPO, encoding: "utf8" }));
  const number = build ?? built ?? String(commits() + 1);
  const version = `${base}+${number}`;
  const shown = `${base}-${number}`;
  const browserPath = findBrowser();
  rmSync(WORK, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  mkdirSync(WORK, { recursive: true });
  mkdirSync(OUT_DIR, { recursive: true });

  let vite = null;
  let page = null;
  try {
    vite = await startVite(version);
    console.log(`Vite ${vite.url}, browser ${browserPath}, version ${shown}`);
    page = await launchBrowser(browserPath, path.join(WORK, "profile"));
    for (const scene of scenes) {
      // A check scene may ask for a phone-sized window of its own (`width`), below --width's range.
      WIDTH = scene.width ?? width;
      for (const scheme of SCHEMES) {
        const raw = await render(page, vite.url, scene, scheme, { look, lang }).catch(
          async (error) => {
            // What the page showed when the scene got stuck, kept next to the work folder.
            const failed = path.join(REPO, `tests/.tmp/readme-shots-failed-${scene.name}.png`);
            await page
              .screenshot()
              .then((shot) => writeFileSync(failed, shot))
              .then(() => console.error(`The page as it stood: ${path.relative(REPO, failed)}`))
              .catch(() => undefined);
            throw error;
          },
        );
        const optimized = stampVersion(optimizePng(raw), shown);
        const { width, height } = pngSize(optimized);
        const name =
          out === null
            ? `${scene.file}-${scheme}.png`
            : `${scene.file}-${look ?? scene.look ?? "hangar"}-${width}-${lang ?? "en"}-${scheme}.png`;
        if (width !== WIDTH || height !== HEIGHT) {
          throw new Error(`${name}: got ${width} x ${height}, expected ${WIDTH} x ${HEIGHT}.`);
        }
        if (optimized.length > scene.maxBytes) {
          throw new Error(
            `${name}: ${optimized.length} bytes, more than the ${scene.maxBytes} allowed.`,
          );
        }
        const target = path.join(OUT_DIR, name);
        writeFileSync(target, optimized);
        console.log(
          `${path.relative(REPO, target)}: ${width} x ${height}, ${Math.round(optimized.length / KB)} KB` +
            ` (raw ${Math.round(raw.length / KB)} KB)`,
        );
      }
    }
    const problems = page.logs.filter((line) => /^(error|exception)|unmocked/i.test(line));
    if (problems.length > 0) console.warn(`Page reported:\n  ${problems.join("\n  ")}`);
  } finally {
    await page?.close().catch(() => undefined);
    await vite?.server.close().catch(() => undefined);
    removeWork();
  }
}

main().catch((error) => {
  console.error(`readme-shots: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
});
