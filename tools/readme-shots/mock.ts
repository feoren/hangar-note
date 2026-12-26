// In-memory stand-in for the Tauri backend, used only for the README screenshots. It answers the
// IPC calls the frontend makes (src/api.ts and the window label main.tsx reads) with a fictional
// set of notes: private notes, the notes of three project folders and, in the scenes that show
// it, Hangar Drive syncing most of them. The driver (run.mjs) picks what each screenshot shows by
// clicking through the real frontend. Nothing here talks to a real process, file or network, and
// every name in it is made up.

import { listenLocked, lockedHandlers } from "./lockedMock";
import type {
  Category,
  DeletedCategory,
  DeletedTemplate,
  DriveSyncView,
  FolderInfo,
  LinkTarget,
  CleanupNote,
  NoteRow,
  OpenedNote,
  OpenTasks,
  QuickHit,
  Settings,
  SettingsView,
  ShortcutView,
  SearchLook,
  Status,
  Template,
} from "../../src/api";
import type { AppearancePrefs } from "../../src/appearance";
import { drawPicture } from "./pictures";
import { drawRouteMap, drawRouteThumbnail } from "./routeMap";
import type { CardPlace } from "../../src/cardLayout";
import { lineDue, ruleWord } from "../../src/dueDates";
import { isNoteColor, type CustomColor, type NoteColor } from "../../src/colors";
import { resolveLink, textLinks } from "../../src/links";
import { LANGUAGES } from "../../src/i18n";
import { todayTitle } from "../../src/templates";
import type { NoteVersions, VersionRow } from "../../src/versions";
import { APP_VERSION } from "../../src/version";
import thirdPartyNotices from "../../THIRD_PARTY_NOTICES.md?raw";
import { DICTATION_OFF } from "../../src/dictation";

interface ReadmeShotsControl {
  /** Set by the driver right before the screenshot: the clock stands still. */
  freeze: boolean;
}

declare global {
  interface Window {
    __readmeShots: ReadmeShotsControl;
    __TAURI_INTERNALS__: unknown;
  }
}

type Args = Record<string, unknown>;

const control: ReadmeShotsControl = { freeze: false };
window.__readmeShots = control;

/** What run.mjs stored for the scene before the app starts. */
function stored(key: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

const SCENE = ((): string => {
  const value = stored("readmeShots.scene");
  return typeof value === "string" ? value : "overview";
})();
const LOOK = stored("readmeShots.look") === "paper" ? "paper" : "hangar";
/** The app's language for a check (run.mjs `--lang`); English for the README's images. */
const LANGUAGE = LANGUAGES.find((code) => code === stored("readmeShots.language")) ?? "en";
/** The scenes that show Hangar Drive at work; in the others there is no Hangar Drive. */
const DRIVE = SCENE === "drive" || SCENE === "settings";
/** The scenes of text snippets, clean up and "show again later" (ADR 0072 to 0074). */
const TOOLS_SCENE = SCENE.startsWith("tools-");
/** The scenes of "Send to Hangar"; in the others no note waits there. */
const TO_HANGAR = SCENE === "to-hangar" || SCENE === "to-hangar-sticky";
/**
 * The branch atlas-web has checked out in the scene of the branch's note (ADR 0027); in the others
 * no project folder is a repository, so no branch button shows.
 */
const BRANCH =
  SCENE === "branch" || SCENE === "branch-draft"
    ? { branch: "feature/login-form", title: "feature/login-form" }
    : null;
/**
 * Whether the branch already has its note (`branch`, the README's scene); in `branch-draft` the
 * button starts one.
 */
const BRANCH_HAS_NOTE = SCENE === "branch";
const BRANCH_NOTE_ID = "b0b1b2b3b4b5";
/**
 * The scenes of sticky notes shown only with their project (ADR 0028): atlas-web's "Deploy steps"
 * sits on the desktop with the option on, and in `project-hidden` another project is active in
 * Hangar, so its sticky note is hidden right now.
 */
const PROJECT_STICKY =
  SCENE === "project-sticky" || SCENE === "project-hidden" || SCENE === "program-hidden";
const PROJECT_STICKY_ID = "aa11bb22cc33";
/** The import scene of a new user (ADR 0029): nothing written anywhere yet. */
const NO_NOTES = SCENE === "import-empty" || SCENE.startsWith("intro");
/** The import scene of a run under way (ADR 0029): `import_run` never answers. */
const IMPORT_RUNNING = SCENE === "import-running";
/** The sticky note's frame (sticky.html) loads the app with `?window=<label>`. */
const LABEL = new URLSearchParams(location.search).get("window") ?? "hub";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

// A fixed clock, so every time the app shows ("5 min ago") is the same in each run: it starts at
// FIXED_START and stands at SHOT_TIME once the driver freezes the scene. `new Date()` without
// arguments reads the same clock; every other form and every static method stay real. The day is a
// Thursday: the release is planned for the next morning, "Tomorrow" in the open tasks.
const FIXED_START = Date.UTC(2026, 11, 10, 14, 30, 0);
const SHOT_TIME = FIXED_START + 30_000;
const realNow = Date.now.bind(Date);
const clockOffset = FIXED_START - realNow();
Date.now = () => (control.freeze ? SHOT_TIME : Math.min(realNow() + clockOffset, SHOT_TIME));
window.Date = new Proxy(Date, {
  construct(target, args: unknown[], newTarget) {
    return Reflect.construct(target, args.length === 0 ? [Date.now()] : args, newTarget);
  },
});

/** A moment `ms` before the screenshot. */
const ago = (ms: number) => SHOT_TIME - ms;

// ---- The notes ---------------------------------------------------------------------------------

const GENERAL_KEY = "general";
const ATLAS_WEB = "C:\\src\\atlas-web";
const ATLAS_API = "C:\\src\\atlas-api";
const ORBIT_DOCS = "C:\\src\\orbit-docs";
/** Folder keys as the backend names them: 32 hex digits per working folder. */
const FOLDER_KEYS: Readonly<Record<string, string>> = {
  [ATLAS_WEB]: "3f2a9c1e7b4d4e0f8a6c5b2d1e9f7a30",
  [ATLAS_API]: "8c1d2e3f4a5b4c6d9e7f0a1b2c3d4e51",
  [ORBIT_DOCS]: "b7e6d5c4a3f24e1d8c0b9a8f7e6d5c42",
};

interface MockNote {
  id: string;
  title: string;
  color: NoteColor;
  updatedAt: number;
  text: string;
  onDesktop?: boolean;
}

const lines = (...rows: string[]) => rows.join("\n");

/** The archive's scene (ADR 0032): a few more finished notes, in the archive from the start. */
const ARCHIVE_SCENE = SCENE === "archive";

/** The README's scene of the open tasks: fewer of them, so every group stands whole in the window. */
const TASKS_SCENE = SCENE === "tasks";
/** The check scenes of "Today" and the calendar (ADR 0062), with a week plan and notes of days. */
const DAY_SCENE = SCENE.startsWith("today") || SCENE.startsWith("calendar");
/** A task ticked only in the README's scene of the open tasks. */
const tickedForTasks = (text: string) => `- [${TASKS_SCENE ? "x" : " "}] ${text}`;
/** A time or a repeat (ADR 0046) that only the README's scene of the open tasks shows. */
const forTasks = (words: string) => (TASKS_SCENE || DAY_SCENE ? ` ${words}` : "");

const RELEASE_CHECKLIST = lines(
  "# Release checklist",
  "",
  "Version **2.4.0** of atlas-web, planned for Friday morning.",
  "",
  "## Before the release",
  "",
  "- [x] Freeze the main branch",
  "- [x] Update the changelog",
  "- [x] Run the full test suite",
  `- [ ] Test the [[Deploy steps]] @2026-12-10${forTasks("16:30")}`,
  `- [ ] Tag the release @2026-12-11${TASKS_SCENE ? " 09:00" : ""}`,
  "",
  "## After the release",
  "",
  "- Announce it in the team channel",
  "- Watch the error rate for an hour",
  "- Close the milestone",
  "",
  "Roll back with `deploy --previous` if the error rate doubles.",
);

/** The person's own colors (ADR 0041), named as somebody might. */
const RASPBERRY: CustomColor = "#e0457b";
const LAGOON: CustomColor = "#1fa8a0";
const ORCHID: CustomColor = "#b455d6";
const MORE_OWN_COLORS: { color: CustomColor; name: string }[] = [
  { color: "#e2703a", name: "Apricot" },
  { color: "#3f8f5b", name: "Fern" },
  { color: "#3d6fd1", name: "Cobalt" },
];

/** The README's scene of the chat: a weekly sync whose last two lines the answer makes tasks of. */
const CHAT_SCENE = SCENE === "chat";

/** The README's scene of notes side by side (ADR 0071): the trip, its budget and a packing list. */
const SIDE_SCENE = SCENE === "side-by-side";
/** The scenes with the route map open in the note of the trip, which is off the desktop then. */
const ROUTE_SCENE = SCENE === "images" || SIDE_SCENE;
/** The README's scenes of the task board and of attached files (ADR 0077, 0065), of one note. */
const KITCHEN_SCENE = SCENE === "task-board" || SCENE === "files";

/**
 * The check scenes of the list (ADR 0079 to 0081): symbols and small pictures on the rows; the
 * name's end chooses the spacing.
 */
const MARK_SCENE = SCENE.startsWith("marks-");
const MARK_SYMBOLS = ["flag", "cart", "star", null, "bulb", "plane", "code"] as const;
/** A light and a dark photo, a transparent drawing, and by the fourth note a file that is broken. */
const MARK_PICTURES: Readonly<Record<number, string>> = {
  0: `assets/${"1".repeat(64)}.png`,
  1: `assets/${"2".repeat(64)}.png`,
  2: `assets/${"3".repeat(64)}.png`,
  3: `assets/${"4".repeat(64)}.png`,
  5: `assets/${"1".repeat(64)}.png`,
};

/** The symbols of the notes in every other scene (ADR 0079), by the note's ID. */
const SYMBOLS: Readonly<Partial<Record<string, string>>> = {
  a1b2c3d4e5f6: "flag",
  b2c3d4e5f6a1: "bulb",
  c3d4e5f6a1b2: "people",
  d4e5f6a1b2c3: "book",
  a6b5c4d3e2f1: "gift",
  c0a1b2c3d4e4: "money",
  c0a1b2c3d4e8: "tool",
};
const symbolFor = (id: string): { symbol?: string } => {
  const symbol = MARK_SCENE ? undefined : SYMBOLS[id];
  return symbol === undefined ? {} : { symbol };
};

/** The pictures in the lists and on the cards of the README's images (ADR 0080), by note. */
const PICTURES: Readonly<Partial<Record<string, string>>> = {
  e5f6a1b2c3d4: `assets/${"a".repeat(64)}.png`,
  d4e5f6a1b2c3: `assets/${"5".repeat(64)}.png`,
  c0a1b2c3d4e2: `assets/${"6".repeat(64)}.png`,
};

function marksOf(order: number, id: string): Partial<NoteRow> {
  if (!MARK_SCENE) {
    const drawn = PICTURES[id];
    return { ...symbolFor(id), ...(drawn === undefined ? {} : { picture: drawn }) };
  }
  const symbol = MARK_SYMBOLS[order % MARK_SYMBOLS.length];
  const picture = MARK_PICTURES[order];
  return {
    ...(symbol === null || symbol === undefined ? {} : { symbol }),
    ...(picture === undefined ? {} : { picture }),
    // One note of a title and a picture alone.
    ...(order === 5 ? { preview: "" } : {}),
  };
}

/** Scenes for images in notes (ADR 0038): what `read_note_image` draws, and one that is gone. */
const IMAGE_SCENE = SCENE.startsWith("images-");
const IMAGE_PATH = `assets/${"a".repeat(64)}.png`;
const PASTED_PATH = `assets/${"b".repeat(64)}.png`;
const MISSING_PATH = `assets/${"0".repeat(64)}.png`;

/** The size of each image there is: a landscape, a very large, a very narrow and a very tall one. */
const IMAGE_SIZES: Readonly<Record<string, readonly [number, number]>> = {
  [IMAGE_PATH]: [960, 540],
  [PASTED_PATH]: [960, 540],
  [`assets/${"c".repeat(64)}.png`]: [6000, 4000],
  [`assets/${"d".repeat(64)}.png`]: [64, 900],
  [`assets/${"e".repeat(64)}.png`]: [700, 5000],
};

/**
 * A small landscape drawn here, so no picture has to be kept in the repository; the README's scene
 * gets the route map (routeMap.ts).
 */
function mockImage(args: Record<string, unknown>): unknown {
  if (ROUTE_SCENE) return drawRouteMap();
  const size = IMAGE_SIZES[String(args.path)];
  if (size === undefined) throw new Error("image-missing");
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = size;
  const draw = canvas.getContext("2d");
  if (!draw) throw new Error("no canvas");
  draw.scale(canvas.width / 960, canvas.height / 540);
  const parts: [string, number, number, number, number][] = [
    ["#9cc9e8", 0, 0, 960, 300],
    ["#f6e3b4", 700, 70, 90, 90],
    ["#3f7fa6", 0, 300, 960, 120],
    ["#e6cf9f", 0, 420, 960, 120],
  ];
  for (const [color, x, y, width, height] of parts) {
    draw.fillStyle = color;
    draw.fillRect(x, y, width, height);
  }
  return { mime: "image/png", data: canvas.toDataURL("image/png").split(",")[1] ?? "" };
}

/** The motifs of the list's pictures, drawn on a square: color, x, y, width, height. */
const MOTIFS: Readonly<Record<string, readonly [string, number, number, number, number][]>> = {
  // A beach under a bright sky.
  "1": [
    ["#a9d3f0", 0, 0, 96, 56],
    ["#ffd76a", 62, 12, 18, 18],
    ["#3f8fb5", 0, 50, 96, 22],
    ["#e8cf9a", 0, 72, 96, 24],
    ["#c2553d", 20, 66, 16, 12],
  ],
  // A city at night.
  "2": [
    ["#141a33", 0, 0, 96, 96],
    ["#f2eecb", 66, 12, 14, 14],
    ["#262f55", 8, 42, 24, 54],
    ["#303a66", 36, 28, 26, 68],
    ["#262f55", 66, 52, 24, 44],
    ["#f5c14f", 44, 38, 5, 6],
    ["#f5c14f", 53, 56, 5, 6],
    ["#f5c14f", 16, 54, 5, 6],
  ],
  // A dark line drawing with nothing behind it.
  "3": [
    ["#23262b", 14, 14, 68, 6],
    ["#23262b", 14, 14, 6, 68],
    ["#23262b", 76, 14, 6, 68],
    ["#23262b", 14, 76, 68, 6],
    ["#23262b", 30, 34, 36, 6],
    ["#23262b", 30, 48, 36, 6],
    ["#b4412f", 30, 62, 22, 6],
  ],
};

/** A note's thumbnail, as the backend cuts one; `null` for the broken file. */
function mockThumbnail(args: Record<string, unknown>): unknown {
  const drawn = String(args.path).charAt("assets/".length);
  if (drawn === "a") return drawRouteThumbnail();
  if (drawn === "5") return drawPicture("books");
  if (drawn === "6") return drawPicture("balcony");
  const motif = MOTIFS[drawn];
  if (motif === undefined) return null;
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [96, 96];
  const draw = canvas.getContext("2d");
  if (!draw) throw new Error("no canvas");
  for (const [color, x, y, width, height] of motif) {
    draw.fillStyle = color;
    draw.fillRect(x, y, width, height);
  }
  return { mime: "image/png", data: canvas.toDataURL("image/png").split(",")[1] ?? "" };
}

/** The weekly sync below its title; three scenes have a text of their own. */
function weeklySync(): string[] {
  if (CHAT_SCENE) {
    return [
      "The new search goes live on Friday.",
      "",
      "## Decisions",
      "",
      "- Keep the old index for two more weeks",
      "",
      "## Next steps",
      "",
      "- Somebody has to send the offer to the team",
      "- We still need the meeting room for Thursday",
    ];
  }
  const start =
    SCENE === "format-bar"
      ? [
          "The new search goes live on Friday, **first for our own team**.",
          "",
          "## Decisions",
          "",
          "- Keep the old index for two more weeks",
          "- Show the load test results in the next demo",
          "- One owner per open question",
          "",
          "## Next steps",
          "",
        ]
      : ["Search is twice as fast since the new index.", ""];
  return [
    ...start,
    "- [x] Share the load test results",
    TASKS_SCENE
      ? "- [ ] Send the agenda @2026-12-14 08:30 @weekly"
      : "- [ ] Plan the onboarding flow @2026-12-21",
    tickedForTasks("Walk the team through the [[Release checklist]]"),
  ];
}

/** The week plan and two notes of earlier days, only in the scenes of ADR 0062. */
const dayNotes = (): MockNote[] => [
  {
    id: "d1a2b3c4d5e6",
    title: "This month",
    color: "peach",
    updatedAt: ago(20 * MINUTE),
    text: lines(
      "# This month",
      "",
      "- [ ] Pay the rent @2027-01-01 @monthly",
      "- [ ] Return the drill @2026-12-08",
      "- [ ] Dentist @2026-12-10 16:00",
      "- [ ] Water the plants @2026-12-10 @weekly",
      "- [ ] Dinner @2026-12-12 19:00",
      "- [ ] Bike check @2026-12-16",
      "- [ ] Buy the presents @2026-12-18",
      "- [ ] Send the cards @2026-12-18",
      "- [ ] Pick up the tree @2026-12-22",
      "- [ ] Plan next year @2026-12-29",
    ),
  },
  ...[2, 7, 9].map((day) => ({
    id: `d0000000000${String(day)}`,
    title: todayTitle(new Date(2026, 11, day, 12), LANGUAGE),
    color: "sand" as const,
    updatedAt: ago((10 - day) * DAY),
    text: lines("Notes of the day."),
  })),
];

/** The check scenes of attached files (ADR 0065): made-up files a note links, one gone. */
const FILE_SCENE = SCENE.startsWith("files-");
const FILES: Readonly<Record<string, { name: string; size: number; action: "open" | "show" }>> = {
  [`files/${"1".repeat(32)}/Booking.pdf`]: { name: "Booking.pdf", size: 245_760, action: "open" },
  [`files/${"2".repeat(32)}/Budget%202027.xlsx`]: {
    name: "Budget 2027.xlsx",
    size: 18_432,
    action: "open",
  },
  [`files/${"3".repeat(32)}/deploy.ps1`]: { name: "deploy.ps1", size: 1_320, action: "show" },
};
/** The files of the kitchen's note, in the README's scene. */
const KITCHEN_FILES: typeof FILES = {
  [`files/${"4".repeat(32)}/Floor%20plan.pdf`]: {
    name: "Floor plan.pdf",
    size: 412_300,
    action: "open",
  },
  [`files/${"5".repeat(32)}/Cabinet%20offer.pdf`]: {
    name: "Cabinet offer.pdf",
    size: 184_100,
    action: "open",
  },
  [`files/${"6".repeat(32)}/Costs.xlsx`]: { name: "Costs.xlsx", size: 21_800, action: "open" },
  [`files/${"7".repeat(32)}/Before.jpg`]: { name: "Before.jpg", size: 2_640_000, action: "open" },
};

function fileLines(): string[] {
  if (!FILE_SCENE) return [];
  const [booking, budget, script] = Object.entries(FILES).map(
    ([address, file]) => `[${file.name}](${address})`,
  );
  return [
    "",
    booking ?? "",
    budget ?? "",
    script ?? "",
    `[Old.pdf](files/${"0".repeat(32)}/Old.pdf)`,
  ];
}

function mockFile(args: Record<string, unknown>): unknown {
  const file = FILES[String(args.address)] ?? KITCHEN_FILES[String(args.address)];
  if (file === undefined) throw new Error("file-missing");
  return file;
}

/** The kitchen's note: an important box, its files and the tasks its board shows. */
const kitchenNote = (): MockNote => ({
  id: "c0a1b2c3d4e8",
  title: "Kitchen renovation",
  color: "sky",
  updatedAt: ago(MINUTE),
  text: lines(
    "# Kitchen renovation",
    "",
    "> [!IMPORTANT]",
    "> The water is off on Monday from 8 to 12.",
    "",
    ...Object.entries(KITCHEN_FILES).map(([address, file]) => `[${file.name}](${address})`),
    "",
    "## Tasks",
    "",
    "- [ ] Order the worktop @2026-12-14",
    "- [ ] Choose the tiles",
    "  - [x] Ask for samples",
    "  - [ ] Compare the prices",
    "- [ ] Book the electrician @2026-12-17",
    "- [ ] Paint the walls #doing",
    "- [ ] Sell the old cabinets #doing",
    "- [x] Measure the room",
    "- [x] Compare three offers",
    "- [x] Empty the cupboards",
  ),
});

/** The check scenes of callouts, the task board, merging and link suggestions. */
const WRITING_SCENE = SCENE.startsWith("write-");

const PRIVATE: MockNote[] = [
  ...(WRITING_SCENE
    ? [
        {
          id: "c0a1b2c3d4e7",
          title: "Reise planen",
          color: "sky" as const,
          updatedAt: ago(MINUTE),
          text: lines(
            "# Reise planen",
            "",
            "> [!TIP]",
            "> Früh buchen lohnt sich, die Züge sind schnell voll.",
            "",
            "> [!WARNING]",
            "> Der Ausweis läuft im März ab.",
            "",
            "- [ ] Zimmer reservieren @2027-01-08",
            "  - [x] Angebote vergleichen",
            "  - [ ] Anfrage schicken",
            "- [ ] Zug buchen #doing",
            "- [ ] Koffer suchen",
            "- [x] Urlaub eintragen",
            "",
            "Packliste in den Shell snippets, Lektüre aus der Reading list",
          ),
        },
      ]
    : []),
  ...(DAY_SCENE ? dayNotes() : []),
  ...(KITCHEN_SCENE ? [kitchenNote()] : []),
  {
    id: "a1b2c3d4e5f6",
    title: "Release checklist",
    color: "lemon",
    updatedAt: ago(4 * MINUTE),
    // Shorter in the files scenes, so the cards stand in the window.
    text: FILE_SCENE
      ? lines("# Release checklist", "", "Everything for the trip and the release.", ...fileLines())
      : RELEASE_CHECKLIST,
  },
  {
    id: "b2c3d4e5f6a1",
    title: "API ideas",
    color: "sky",
    updatedAt: ago(48 * MINUTE),
    text: lines(
      "# API ideas",
      "",
      "- Cursor based paging for `/v2/orders`",
      "- A `dryRun` flag on every write",
      "- Webhooks with signed payloads, see [[Webhook design]]",
      "- Rate limits per token, not per address",
      "",
      "```ts",
      "// Paging by cursor: 50 orders at a time",
      "export async function openOrders(api: Api): Promise<Order[]> {",
      "  const orders: Order[] = [];",
      "  let cursor: string | null = null;",
      "  do {",
      '    const page = await api.orders.list({ after: cursor, status: "open" });',
      "    orders.push(...page.items);",
      "    cursor = page.next;",
      "  } while (cursor !== null);",
      "  return orders;",
      "}",
      "```",
    ),
  },
  {
    id: "c3d4e5f6a1b2",
    title: "Weekly sync",
    color: "mint",
    updatedAt: ago(3 * HOUR),
    text: lines(
      "# Weekly sync",
      "",
      ...weeklySync(),
      ...(IMAGE_SCENE
        ? [
            "",
            // The width a person chose (scene "images-size").
            `![The coast${SCENE === "images-size" ? "|420" : ""}](${IMAGE_PATH})`,
            "",
            "Text below the image.",
            "",
            `![](${MISSING_PATH})`,
            "",
            "```",
            `![](${IMAGE_PATH})`,
            "```",
            "",
            "Pasted: ",
          ]
        : []),
    ),
  },
  {
    id: "d4e5f6a1b2c3",
    title: "Reading list",
    color: "indigo",
    updatedAt: ago(DAY + 2 * HOUR),
    text: lines(
      "# Reading list",
      "",
      "- Designing Data-Intensive Applications",
      "- The Art of Unix Programming",
      "- Refactoring, second edition",
    ),
  },
  {
    id: "e5f6a1b2c3d4",
    title: "Trip to the coast",
    color: "peach",
    updatedAt: ROUTE_SCENE ? ago(2 * MINUTE) : ago(2 * DAY),
    text: lines(
      "# Trip to the coast",
      "",
      ...(ROUTE_SCENE
        ? ["Three stops, all within walking distance.", "", `![Our route|420](${IMAGE_PATH})`, ""]
        : []),
      ...(IMAGE_SCENE ? [`![](${IMAGE_PATH})`, ""] : []),
      "- [x] Book the train",
      tickedForTasks("Pack the rain jacket"),
      "- [ ] Find a place for dinner",
      ...(SCENE === "files-sticky" ? fileLines().slice(0, 3) : []),
    ),
    onDesktop: !ROUTE_SCENE,
  },
  {
    id: "f6a1b2c3d4e5",
    title: "Shell snippets",
    color: "teal",
    updatedAt: ago(5 * DAY),
    text: lines(
      "# Shell snippets",
      "",
      "Find large files: `du -ah . | sort -rh | head -20`",
      "",
      "Clean merged branches: `git branch --merged | grep -v main`",
    ),
  },
  {
    id: "a6b5c4d3e2f1",
    title: "Gift ideas",
    color: RASPBERRY,
    updatedAt: ago(9 * DAY),
    text: lines("# Gift ideas", "", "- A good notebook", "- Concert tickets", "- A plant"),
  },
  // A long note with sections (ADR 0063), only in the scenes that start with "sections".
  ...(SCENE.startsWith("sections")
    ? [
        {
          id: "c0a1b2c3d4e6",
          title: "Handbuch Gartenverein",
          color: "mint" as const,
          updatedAt: ago(MINUTE),
          text: lines(
            "# Handbuch Gartenverein",
            "",
            "Alles, was neue Mitglieder in den ersten Wochen wissen wollen. Wer etwas ergänzt, schreibt es gleich an die passende Stelle, dann bleibt das Handbuch für alle kurz und verlässlich.",
            "",
            "## Ankommen",
            "",
            "Den Schlüssel gibt es bei Mira, jeden Samstag zwischen zehn und zwölf Uhr am Tor. Die ersten beiden Wochen begleitet euch eine Patin oder ein Pate und zeigt, wo alles steht.",
            "",
            "- [x] Schlüssel abholen",
            "- [ ] Namensschild am Beet anbringen",
            "- [ ] In die Gießliste eintragen",
            "",
            "## Beete und Wasser",
            "",
            "Gegossen wird morgens oder abends, nie in der Mittagssonne. Die Tonnen füllen sich über die Dachrinne; ist eine leer, nehmt bitte die nächste und nicht den Schlauch.",
            "",
            "### Wer wann gießt",
            "",
            "| Woche | Beete Nord | Beete Süd | Gewächshaus | Kompost | Vertretung |",
            "| --- | --- | --- | --- | --- | --- |",
            "| 14 | Mira und Jonas | Familie Sommer | Tarek | Lena | Ruben, falls es sehr heiß wird |",
            "| 15 | Lena | Tarek und Aylin | Familie Sommer | Jonas | Mira |",
            "| 16 | Ruben | Jonas | Mira | Aylin | Familie Sommer |",
            "",
            "### Regenmesser",
            "",
            "Der kleine Sensor schreibt jede Stunde eine Zeile. So holt ihr die Werte der letzten Woche:",
            "",
            "```sh",
            "# Kein Abschnitt, nur ein Kommentar",
            "regen --woche 14 --beete nord,sued --einheit liter --ausgabe tabelle --sortiert-nach datum",
            "```",
            "",
            "## Werkzeug",
            "",
            "Alles hängt im Schuppen an der Wand, jedes Teil an seinem Umriss. Nach dem Gebrauch kurz abbürsten und zurückhängen.",
            "",
            "- Spaten, Grabegabel, drei Rechen",
            "- Zwei Schubkarren, eine davon mit neuem Reifen",
            "- Scheren in der oberen Schublade",
            "",
            "## Feste und Termine",
            "",
            "Das Sommerfest ist am letzten Samstag im Juni. Jede Familie bringt etwas mit, Grill und Bänke sind da.",
            "",
            "### Sommerfest",
            "",
            "- [ ] Lichterketten prüfen",
            "- [ ] Bänke aus dem Keller holen",
            "",
            "### Erntedank",
            "",
            "Im September kochen wir zusammen, was die Beete hergeben.",
            "",
            "## Wenn etwas kaputt ist",
            "",
            "Schreibt es auf den Zettel am Schuppen und sagt Tarek Bescheid. Kleine Dinge repariert ihr gern selbst.",
          ),
        },
      ]
    : []),
  // The note that calculates (ADR 0047), only in its scene and beside the trip.
  ...(SCENE === "sums" || SIDE_SCENE
    ? [
        {
          id: "c0a1b2c3d4e4",
          title: "Trip budget",
          color: "mint" as const,
          updatedAt: ago(2 * MINUTE),
          text: lines(
            "# Trip budget",
            "",
            ...(SIDE_SCENE ? [] : ["Three nights, four people.", ""]),
            "Train: 4 * 38.50 = 154",
            "House: 3 * 145 =",
            "Bikes: 4 * 12 * 2 =",
            "Food: 4 * 3 * 25 + 10 % =",
            "",
            "Per person: (154 + 435 + 96 + 330) / 4 =",
            ...(SIDE_SCENE ? [] : ["", "- [x] Book the house", "- [ ] Reserve the bikes"]),
          ),
        },
      ]
    : []),
  ...(SIDE_SCENE
    ? [
        {
          id: "c0a1b2c3d4e5",
          title: "Packing list",
          color: "sky" as const,
          updatedAt: ago(5 * MINUTE),
          text: lines(
            "# Packing list",
            "",
            "- [x] Tickets",
            "- [x] Sun cream",
            "- [ ] Rain jacket",
            "- [ ] Swimwear",
            "- [ ] Charger",
          ),
        },
      ]
    : []),
  // More cards for the README's picture of the board, each in one of the newer colors.
  ...(SCENE === "paper"
    ? [
        {
          id: "c0a1b2c3d4e1",
          title: "Sourdough",
          color: "amber" as const,
          updatedAt: ago(3 * DAY),
          text: lines("# Sourdough", "", "500 g flour, 350 g water, 100 g starter, 10 g salt."),
        },
        {
          id: "c0a1b2c3d4e2",
          title: "Balcony",
          color: "lime" as const,
          updatedAt: ago(4 * DAY),
          text: lines("# Balcony", "", "- [x] Repot the basil", "- [ ] Order tomato seeds"),
        },
        {
          id: "c0a1b2c3d4e3",
          title: "Interview questions",
          color: ORCHID,
          updatedAt: ago(6 * DAY),
          text: lines(
            "# Interview questions",
            "",
            "- What would you remove first?",
            "- Which bug taught you the most?",
          ),
        },
      ]
    : []),
  // Finished notes that only the archive scene has, all of them archived (ARCHIVED).
  ...(ARCHIVE_SCENE
    ? [
        {
          id: "a0c1e2d3b4f1",
          title: "Conference talk draft",
          color: "lilac" as const,
          updatedAt: ago(12 * DAY),
          text: lines("# Conference talk draft", "", "Thirty minutes on calm interfaces."),
        },
        {
          id: "a0c1e2d3b4f2",
          title: "Moving checklist",
          color: "sand" as const,
          updatedAt: ago(26 * DAY),
          text: lines("# Moving checklist", "", "- [x] Book the van", "- [x] Forward the mail"),
        },
      ]
    : []),
];

const PROJECT_NOTES: Readonly<Record<string, MockNote[]>> = {
  [ATLAS_WEB]: [
    {
      id: "aa11bb22cc33",
      title: "Deploy steps",
      color: "mint",
      updatedAt: ago(12 * MINUTE),
      text: lines(
        "# Deploy steps",
        "",
        "1. `pnpm build` on a clean checkout",
        "2. Upload the bundle to staging",
        "3. Smoke test the checkout flow, known issues in [[Bug triage]]",
        "4. Promote staging to production",
        "",
        "## Checks",
        "",
        "- [x] Cache headers on the assets",
        "- [x] Source maps stay private",
        tickedForTasks("The bundle stays within the [[Performance budget]]"),
        "- [ ] Error tracking gets the release @2026-12-10",
        "",
        "Keep the previous bundle for a quick rollback.",
      ),
    },
    {
      id: "bb22cc33dd44",
      title: "Bug triage",
      color: "rose",
      updatedAt: ago(2 * HOUR),
      text: lines(
        "# Bug triage",
        "",
        "- [ ] Date picker jumps a month @2026-12-08",
        tickedForTasks("Avatar upload fails over 5 MB @2026-12-15"),
        "- [x] Footer overlaps on small phones",
        "",
        "Fixes ship with the next run of [[Deploy steps]].",
      ),
    },
    {
      id: "cc33dd44ee55",
      title: "Design review",
      color: "sky",
      updatedAt: ago(DAY + 5 * HOUR),
      text: lines(
        "# Design review",
        "",
        "Fewer colors in the dashboard, one accent only.",
        "Larger touch targets in the settings.",
      ),
    },
    {
      id: "dd44ee55ff66",
      title: "Performance budget",
      color: "sand",
      updatedAt: ago(3 * DAY),
      text: lines(
        "# Performance budget",
        "",
        "- Script under 170 KB compressed",
        "- First paint under 1.2 s on a mid phone",
      ),
    },
    ...(ARCHIVE_SCENE
      ? [
          {
            id: "a0c1e2d3b4f4",
            title: "Landing page launch",
            color: "sky" as const,
            updatedAt: ago(8 * DAY),
            text: lines("# Landing page launch", "", "- [x] Copy reviewed", "- [x] Live on Monday"),
          },
        ]
      : []),
    // The note of the checked out branch (ADR 0027), only in the scene that opens it.
    ...(BRANCH_HAS_NOTE
      ? [
          {
            id: BRANCH_NOTE_ID,
            title: "feature/login-form",
            color: "peach" as const,
            updatedAt: ago(25 * MINUTE),
            text: lines(
              "# feature/login-form",
              "",
              "Sign in with a passkey first, the password only as a fallback.",
              "",
              "## To do",
              "",
              "- [x] Form layout and field validation",
              "- [x] A clear message for a wrong password",
              "- [ ] Passkey sign in",
              "- [ ] Lock the form for a minute after five tries",
              "- [ ] Tests for the lockout",
              "",
              "## Notes",
              "",
              "- Spacing and focus states as agreed in [[Design review]]",
              "- Keep the form under 20 KB, see [[Performance budget]]",
            ),
          },
        ]
      : []),
  ],
  [ATLAS_API]: [
    {
      id: "ee55ff66aa77",
      title: "Schema changes",
      color: "mint",
      updatedAt: ago(6 * HOUR),
      text: lines(
        "# Schema changes",
        "",
        "- Add an `archived` flag to orders",
        "- Index on `email`",
      ),
    },
    {
      id: "ff66aa77bb88",
      title: "Load test notes",
      color: "slate",
      updatedAt: ago(4 * DAY),
      text: lines("# Load test notes", "", "2,000 requests per second hold at p99 under 80 ms."),
    },
    ...(ARCHIVE_SCENE
      ? [
          {
            id: "a0c1e2d3b4f3",
            title: "v1 API sunset",
            color: "slate" as const,
            updatedAt: ago(40 * DAY),
            text: lines("# v1 API sunset", "", "The last v1 client moved on in October."),
          },
        ]
      : []),
  ],
  [ORBIT_DOCS]: [
    {
      id: "a7b8c9d0e1f2",
      title: "Outline",
      color: "peach",
      updatedAt: ago(7 * DAY),
      text: lines("# Outline", "", "1. Getting started", "2. Guides", "3. Reference"),
    },
  ],
};

/** The sticky note on the desktop: the trip with its checklist. */
const STICKY_NOTE = PRIVATE.find((note) => note.onDesktop === true);

// ---- Categories (ADR 0011) ---------------------------------------------------------------------

const CATEGORIES: Category[] = [
  { id: "c1a2b3c4-0000-4000-8000-000000000001", name: "Release", color: "lemon" },
  { id: "c1a2b3c4-0000-4000-8000-000000000002", name: "Ideas", color: "sky" },
  { id: "c1a2b3c4-0000-4000-8000-000000000003", name: "Personal", color: "mint" },
];
const [RELEASE, IDEAS, PERSONAL] = CATEGORIES.map((category) => category.id);

/**
 * The categories of each note by its ID; the rest have none. The trip has none, so the categories
 * scene can drag it onto "Personal".
 */
const MEMBERS: Record<string, string[]> = Object.fromEntries(
  Object.entries({
    a1b2c3d4e5f6: [RELEASE],
    b2c3d4e5f6a1: [IDEAS, RELEASE],
    d4e5f6a1b2c3: [PERSONAL],
    f6a1b2c3d4e5: [IDEAS],
    a6b5c4d3e2f1: [PERSONAL],
    aa11bb22cc33: [RELEASE],
  }).map(([id, members]) => [id, members.filter((each): each is string => each !== undefined)]),
);

function categoriesOf(id: string): string[] {
  return MEMBERS[id] ?? [];
}

/** Files the note `id` in `category` or takes it out, and answers its categories. */
function setMember(id: string, category: string, member: boolean): string[] {
  const rest = categoriesOf(id).filter((each) => each !== category);
  MEMBERS[id] = member ? [...rest, category] : rest;
  return MEMBERS[id];
}

// ---- Pins, the note of the day and templates (ADR 0015) ----------------------------------------

/** The gift ideas stay on top of Private, however old their last change is. */
const PINNED = new Set<string>(["a6b5c4d3e2f1"]);

/**
 * The archive (ADR 0032). The other scenes have none; the archive's scene starts with six finished
 * notes of three places in it, which `list_notes` leaves out and `list_archive` lists.
 */
const ARCHIVED = new Set<string>(
  ARCHIVE_SCENE
    ? [
        "d4e5f6a1b2c3",
        "f6a1b2c3d4e5",
        "a0c1e2d3b4f1",
        "a0c1e2d3b4f2",
        "a0c1e2d3b4f3",
        "a0c1e2d3b4f4",
      ]
    : [],
);

/** Two templates of the person's own, for the menu beside "+" and the settings. */
const TEMPLATES: Template[] = [
  {
    id: "7e3a1c2b-0000-4000-8000-000000000001",
    name: "Weekly review",
    text: "# Weekly review\n\n## Done\n\n- \n\n## Next week\n\n- [ ] \n",
  },
  {
    id: "7e3a1c2b-0000-4000-8000-000000000002",
    name: "Bug report",
    text: "# Bug\n\nSteps:\n\n1. \n\nExpected: \nActual: \n",
  },
];
/** What `delete_template` took away, kept here as the backend keeps it for "Undo". */
const deletedTemplates: { template: Template; position: number }[] = [];

let nextCategory = CATEGORIES.length + 1;
/** What `delete_category` took away, so `restore_category` can bring the same object back. */
const takenAway: DeletedCategory[] = [];

function folderKeyOf(path: string | null): string {
  return path === null ? GENERAL_KEY : (FOLDER_KEYS[path] ?? GENERAL_KEY);
}

function notesOf(path: string | null): MockNote[] {
  if (NO_NOTES) return [];
  return path === null ? PRIVATE : (PROJECT_NOTES[path] ?? []);
}

/** The folder a call names (`{ folder: { path } }`). */
function folderPath(args: Args): string | null {
  const folder = args.folder;
  if (typeof folder !== "object" || folder === null || !("path" in folder)) return null;
  return typeof folder.path === "string" ? folder.path : null;
}

function onDesktop(note: MockNote): boolean {
  return note.onDesktop === true || (PROJECT_STICKY && note.id === PROJECT_STICKY_ID);
}

/** Where cards lie on the paper look's board (ADR 0039): some placed by hand in its scenes. */
const CARDS = new Map<string, CardPlace>(
  SCENE === "paper"
    ? [
        ["a1b2c3d4e5f6", { x: 20, y: 8, z: 1 }],
        ["e5f6a1b2c3d4", { x: 56, y: 302, z: 2 }],
        ["f6a1b2c3d4e5", { x: 16, y: 518, z: 3 }],
        ["b2c3d4e5f6a1", { x: 420, y: 16, z: 4 }],
        ["d4e5f6a1b2c3", { x: 458, y: 208, z: 5 }],
        ["c0a1b2c3d4e2", { x: 412, y: 388, z: 6 }],
        ["a6b5c4d3e2f1", { x: 832, y: 30, z: 7 }],
        ["c3d4e5f6a1b2", { x: 800, y: 184, z: 8 }],
        ["c0a1b2c3d4e3", { x: 850, y: 400, z: 9 }],
        ["c0a1b2c3d4e1", { x: 806, y: 534, z: 10 }],
      ]
    : SCENE.startsWith("paper")
      ? [
          ["a1b2c3d4e5f6", { x: 24, y: 18, z: 1 }],
          ["b2c3d4e5f6a1", { x: 352, y: 54, z: 2 }],
          ["d4e5f6a1b2c3", { x: 566, y: 196, z: 3 }],
        ]
      : [],
);

/** A place as `set_note_cards` takes it. */
function isCardPlace(value: unknown): value is CardPlace {
  return (
    typeof value === "object" &&
    value !== null &&
    "x" in value &&
    "y" in value &&
    "z" in value &&
    [value.x, value.y, value.z].every((side) => typeof side === "number")
  );
}

/** Put away or back (ADR 0074); the harness's clock stands on 10 December 2026. */
function snoozeOf(title: string) {
  const until: Partial<Record<string, string>> = {
    "Weekly sync": "2026-12-10",
    "Reading list": "2026-12-16",
    "API ideas": "2027-01-07",
  };
  const day = until[title];
  return day === undefined ? null : { until: day };
}

/** One row of the clean-up page (ADR 0073). */
function cleanupNote(id: string, title: string, more: Partial<CleanupNote> = {}): CleanupNote {
  return {
    folderKey: GENERAL_KEY,
    path: null,
    id,
    title,
    updatedAt: ago(30 * DAY),
    opened: null,
    version: id,
    color: "amber",
    preview: "Milch, Brot und Kaffee für das Büro",
    pinned: false,
    onDesktop: false,
    inbox: false,
    snooze: null,
    tasks: false,
    reminder: false,
    files: false,
    linked: false,
    ...more,
  };
}

function row(path: string | null, note: MockNote, order: number): NoteRow {
  return {
    folderKey: folderKeyOf(path),
    path,
    id: note.id,
    title: note.title,
    updatedAt: note.updatedAt,
    order,
    color: note.color,
    onDesktop: onDesktop(note),
    categories: categoriesOf(note.id),
    pinned: PINNED.has(note.id),
    archived: ARCHIVED.has(note.id),
    // The check scene of the inbox (ADR 0068): the newest of the listed notes is it.
    inbox: SCENE === "inbox" && note.title === "Weekly sync",
    card: CARDS.get(note.id) ?? null,
    snooze: TOOLS_SCENE ? snoozeOf(note.title) : null,
    preview: note.text,
    ...marksOf(order, note.id),
  };
}

function opened(path: string | null, note: MockNote): OpenedNote {
  return {
    folderKey: folderKeyOf(path),
    path,
    id: note.id,
    title: note.title,
    text: note.text,
    color: note.color,
    onDesktop: onDesktop(note),
    onTop: false,
    // The note's head of the check scenes shows the sign its row has.
    ...(MARK_SCENE && note.title === "API ideas" ? { symbol: "cart" } : symbolFor(note.id)),
    // The check scene of ADR 0018 shows the sticky note see-through.
    seeThrough: SCENE === "see-through" || CALM_STATE === "faded",
    projectOnly: PROJECT_STICKY && note.id === PROJECT_STICKY_ID,
    autoTitled: false,
    version: "v1",
  };
}

/** A new, empty note as `create_note` and `new_sticky` answer it; nothing is stored. */
function newNote(path: string | null): OpenedNote {
  return opened(path, {
    id: "f0e1d2c3b4a5",
    title: "New note",
    color: settings.newNoteColor,
    updatedAt: SHOT_TIME,
    text: "",
  });
}

// ---- Open tasks and links between notes (ADR 0016) ---------------------------------------------

/** Every note with its folder, for the titles of links and the open tasks. */
function allNotes(): { path: string | null; note: MockNote }[] {
  return [
    ...PRIVATE.map((note) => ({ path: null, note })),
    ...Object.entries(PROJECT_NOTES).flatMap(([path, notes]) =>
      notes.map((note) => ({ path, note })),
    ),
  ];
}

function linkTargets(): LinkTarget[] {
  return allNotes().map(({ path, note }) => ({
    folderKey: folderKeyOf(path),
    path,
    id: note.id,
    title: note.title,
    updatedAt: note.updatedAt,
  }));
}

/** The notes linking to a note (ADR 0024), by the rule of ADR 0016, newest first. */
function backlinksOf(path: string | null, id: unknown): LinkTarget[] {
  const key = folderKeyOf(path);
  const targets = linkTargets();
  return allNotes()
    .filter(({ path: from, note }) => {
      if (folderKeyOf(from) === key && note.id === id) return false;
      return textLinks(note.text).some((link) => {
        const found = resolveLink(targets, folderKeyOf(from), link.target);
        return found?.folderKey === key && found.id === id;
      });
    })
    .map(({ path: from, note }) => ({
      folderKey: folderKeyOf(from),
      path: from,
      id: note.id,
      title: note.title,
      updatedAt: note.updatedAt,
    }))
    .sort((a, b) => (b.updatedAt ?? 0) - (a.updatedAt ?? 0));
}

/** The open tasks as the backend finds them: unticked boxes outside fenced code, newest first. */
function openTasksOf(paths: (string | null)[]): OpenTasks {
  const wanted = new Set(paths);
  const notes = allNotes()
    .filter(({ path }) => wanted.has(path))
    .map(({ path, note }) => {
      let fence = false;
      const tasks = note.text.split("\n").flatMap((line, index) => {
        if (/^\s*(`{3,}|~{3,})/.test(line)) fence = !fence;
        const open = fence ? null : /^\s*(?:[-*+]|\d+[.)])\s+\[ \](?=\s|$)(.*)$/.exec(line);
        if (open === null) return [];
        const text = (open[1] ?? "").trim();
        const due = lineDue(line);
        return [
          {
            line: index,
            text,
            due: due?.date ?? null,
            time: due?.time ?? null,
            repeat: due?.repeat == null ? null : ruleWord(due.repeat).slice(1),
          },
        ];
      });
      return {
        folderKey: folderKeyOf(path),
        path,
        id: note.id,
        title: note.title,
        version: "v1",
        updatedAt: note.updatedAt,
        color: note.color,
        ...symbolFor(note.id),
        onDesktop: note.onDesktop === true,
        tasks,
      };
    })
    .filter((note) => note.tasks.length > 0)
    .sort((a, b) => b.updatedAt - a.updatedAt);
  return { notes, cut: false };
}

function folderInfo(path: string | null): FolderInfo {
  const notes = notesOf(path);
  const listed = notes.filter((note) => !ARCHIVED.has(note.id));
  return {
    folderKey: folderKeyOf(path),
    path,
    name: path === null ? null : (path.split("\\").pop() ?? path),
    noteCount: listed.length,
    archivedCount: notes.length - listed.length,
    updatedAt: Math.max(0, ...notes.map((note) => note.updatedAt)),
  };
}

// ---- Settings and status -----------------------------------------------------------------------

/** The color sets of `settings`, as the backend hands them on. */
function appearanceSettings(): Required<AppearancePrefs> {
  return {
    lightAppearance: settings.lightAppearance ?? "light",
    darkAppearance: settings.darkAppearance ?? "dark",
    accent: settings.accent ?? "orange",
  };
}

/** The README's and the guide's scenes that show the list beside a note. */
const WIDE_LIST = [
  "overview",
  "chat",
  "models",
  "task-board",
  "files",
  "find-replace",
  "shared-open",
  "selection",
  "search-tasks",
  "to-hangar",
];

const settings: SettingsView = {
  ...(SCENE.endsWith("-compact") ? { density: "compact" as const } : {}),
  ...(SCENE.endsWith("-airy") ? { density: "airy" as const } : {}),
  language: LANGUAGE,
  theme: "system",
  // The README's scene of the themes wears two of them.
  lightAppearance: SCENE === "themes" ? "paper" : "light",
  darkAppearance: SCENE === "themes" ? "ocean" : "dark",
  accent: "orange",
  newNoteColor: "lemon",
  colorNames: {},
  look: LOOK,
  autostart: false,
  remindersSupported: true,
  // Check scenes of a note in its whole color (ADR 0057).
  noteTint: SCENE.startsWith("tint-full") ? "full" : "calm",
  reminders: true,
  reminderTime: "09:00",
  hubOnTop: false,
  // The scenes whose subject takes the whole window.
  sidebarOpen: ![
    "update-button-folded",
    "paper",
    "colors",
    "themes",
    "chat",
    "models",
    "find-replace",
    "side-by-side",
    "task-board",
    "files",
  ].includes(SCENE),
  cardMode: SCENE === "paper-snap" ? "snap" : "free",
  // A little wider than the default, so "Project folders" and the version stand whole.
  sidebarWidth: SCENE.endsWith("-slim") ? 180 : 248,
  // Wide enough for whole titles beside their symbol, times and pictures.
  listWidth: WIDE_LIST.includes(SCENE) ? 344 : null,
  lastProject: null,
  newNoteShortcut: "win-alt-n",
  newNoteShortcutState: "active",
  // The quick search and the note from the clipboard (ADR 0017), both on.
  quickSearchShortcut: "win-alt-f",
  quickSearchShortcutState: "active",
  clipboardNoteShortcut: "win-alt-v",
  clipboardNoteShortcutState: "active",
  screenClipShortcut: SCENE === "settings-clip" ? "win-alt-s" : "off",
  screenClipShortcutState: SCENE === "settings-clip" ? "active" : "off",
  inboxShortcut: "off",
  inboxShortcutState: "off",
  updateChecks: true,
  keepVersions: true,
  // A person who never used the app (ADR 0064).
  intro: SCENE.startsWith("intro"),
  lockedMinutes: 5,
  linkHints: WRITING_SCENE,
  ownColors: [
    { color: RASPBERRY, name: "Raspberry" },
    { color: LAGOON, name: "Lagoon" },
    { color: ORCHID, name: "Orchid" },
    // Three more only where the settings show them, so the list fills the room beside the picker.
    ...(SCENE === "colors" ? MORE_OWN_COLORS : []),
  ],
};

// ---- Earlier versions (ADR 0019) ---------------------------------------------------------------

/**
 * The release checklist as it was: 25 minutes ago with a step struck from the list since and the
 * old date, two hours ago before a larger deletion took the notes on the rollback, yesterday as
 * Hangar wrote it. Only that note has versions; the others have none yet.
 */
const RELEASE_VERSIONS: { row: VersionRow; text: string }[] = [
  {
    row: {
      id: `${String(ago(25 * MINUTE))}-e`,
      at: ago(25 * MINUTE),
      kind: "edit",
      bytes: 0,
      preview: "# Release checklist",
      same: false,
    },
    text: RELEASE_CHECKLIST.replace("Friday morning", "Thursday evening").replace(
      "- [ ] Tag the release",
      lines("- [ ] Ask QA for a last look", "- [ ] Tag the release"),
    ),
  },
  {
    row: {
      id: `${String(ago(2 * HOUR))}-c`,
      at: ago(2 * HOUR),
      kind: "cut",
      bytes: 0,
      preview: "# Release checklist",
      same: false,
    },
    text: lines(
      RELEASE_CHECKLIST,
      "",
      "## Rollback notes",
      "",
      "- Keep the last two images on the registry",
      "- The database migration of 2.4.0 is reversible",
    ),
  },
  {
    row: {
      id: `${String(ago(DAY + 3 * HOUR))}-o`,
      at: ago(DAY + 3 * HOUR),
      kind: "outside",
      bytes: 0,
      preview: "# Release checklist",
      same: false,
    },
    text: lines(
      "# Release checklist",
      "",
      "- [ ] Freeze the main branch",
      "- [ ] Update the changelog",
    ),
  },
];

/** As the backend's `history::distinct_line`: a version's first line the note lacks now. */
function distinctLine(version: string, now: string): string {
  const present = new Set(now.split("\n").map((line) => line.trim()));
  const rows = version
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");
  return rows.find((line) => !present.has(line)) ?? rows[0] ?? "";
}

function versionsOf(args: Args): NoteVersions {
  const note = notesOf(folderPath(args)).find((each) => each.id === args.id);
  if (!note) throw new Error("not-found");
  const versions =
    note.id === "a1b2c3d4e5f6"
      ? RELEASE_VERSIONS.map(({ row, text }) => ({
          ...row,
          bytes: text.length,
          preview: distinctLine(text, note.text),
        }))
      : [];
  return {
    title: note.title,
    text: note.text,
    version: "v1",
    onDesktop: note.onDesktop === true,
    enabled: true,
    versions,
  };
}

// ---- The quick search (ADR 0017) ---------------------------------------------------------------

/** The start of a note's text on one line, as the backend's excerpt reads. */
function excerptOf(text: string): string {
  const flat = text.replace(/\s+/gu, " ").trim();
  return flat.length > 120 ? `${flat.slice(0, 120)}…` : flat;
}

/** The rows of the quick search: the notes changed last, or the ones the text is in. */
function quickHits(query: string): QuickHit[] {
  const all = [null, ATLAS_WEB, ATLAS_API, ORBIT_DOCS].flatMap((path) =>
    notesOf(path).map((note) => ({ path, note })),
  );
  const wanted = query.trim().toLowerCase();
  const found =
    wanted === ""
      ? [...all].sort((a, b) => b.note.updatedAt - a.note.updatedAt)
      : all
          .filter(({ note }) => `${note.title}\n${note.text}`.toLowerCase().includes(wanted))
          .sort(
            (a, b) =>
              Number(b.note.title.toLowerCase().includes(wanted)) -
                Number(a.note.title.toLowerCase().includes(wanted)) ||
              b.note.updatedAt - a.note.updatedAt,
          );
  return found.slice(0, 8).map(({ path, note }) => ({
    folderKey: folderKeyOf(path),
    id: note.id,
    title: note.title,
    project: path === null ? null : (path.split("\\").pop() ?? path),
    excerpt: excerptOf(note.text),
    updatedAt: note.updatedAt,
    color: note.color,
    ...symbolFor(note.id),
    onDesktop: note.onDesktop === true,
    archived: false,
    // The quick search's scenes show no shared note.
    shared: false,
  }));
}

/** The states a calm sticky note is checked in (ADR 0064): `calm-state-<state>[-hover]`. */
const CALM_STATE = /^calm-state-([a-z]+)/.exec(SCENE)?.[1] ?? null;
/** A save that never answers, in every kind of sticky note. */
const SAVE_WAITS = /-waiting(-hover)?$/.test(SCENE);

const status: Status = {
  access:
    CALM_STATE === "readonly"
      ? { state: "readOnly", reason: "otherWriter" }
      : { state: "writable" },
  rootKind: "hangar",
  project: null,
};

/**
 * Every note synced except the one on the desktop and the gift ideas, two minutes ago: those two
 * are still on their way, so the sign in the title area runs and its bubble counts them.
 */
function driveView(): DriveSyncView {
  const synced: Record<string, string[]> = {
    [GENERAL_KEY]: PRIVATE.filter(
      (note) => note.onDesktop !== true && note.color !== RASPBERRY,
    ).map((note) => note.id),
  };
  for (const [path, notes] of Object.entries(PROJECT_NOTES)) {
    synced[folderKeyOf(path)] = notes.map((note) => note.id);
  }
  const pending = PRIVATE.length - (synced[GENERAL_KEY]?.length ?? 0);
  return {
    phase: "active",
    folderName: "Notes",
    lastSyncMs: ago(2 * MINUTE),
    synced,
    pending,
    paused: 0,
    conflicts: 0,
  };
}

// ---- Shared project notes (ADR 0021) -----------------------------------------------------------

/**
 * The state of atlas-web's shared notes in the scenes: a repository without them
 * (`shared-setup`), locked on this computer (`shared-locked`), or open with three notes
 * (`shared-open`, `shared-page`, and `shared-search`, where the notes area's search finds them);
 * `shared-unlock` is locked too. A team's notes open through
 * Hangar while its key is renewed, one note still sealed with an old key (`shared-team`,
 * `shared-team-page`), or a team's notes while Hangar is not running (`shared-team-off`). The
 * earlier versions of a shared note (ADR 0023) show open (`shared-versions`) and as a team's
 * (`shared-versions-team`). The team level (`team-level`) shows atlas-web's team notes open
 * and atlas-api's team notes while Hangar is not running; the README's team scene (`team`) shows
 * the team notes of all three projects open. Every other folder, and every other
 * scene, is no repository, so the README's images show no "Shared" group.
 */
const SHARED_SCENE =
  SCENE === "shared-setup"
    ? "off"
    : SCENE === "shared-changed" || SCENE === "shared-accept"
      ? "changed"
      : SCENE === "shared-locked" || SCENE === "shared-unlock"
        ? "locked"
        : SCENE === "shared-open" ||
            SCENE === "shared-page" ||
            SCENE === "sections-shared-focus" ||
            SCENE === "shared-search" ||
            SCENE === "shared-versions"
          ? "open"
          : SCENE === "shared-team" ||
              SCENE === "shared-team-page" ||
              SCENE === "shared-versions-team"
            ? "team"
            : SCENE === "shared-team-off"
              ? "teamOff"
              : SCENE === "team-level"
                ? "teamLevel"
                : SCENE === "team"
                  ? "teamAll"
                  : null;
/**
 * A shared note on the desktop (ADR 0021 and 0022, "Sticky notes and sending"), in the window
 * `shared-note-0`: open with its text (`shared-sticky`), its vault locked on this computer
 * (`shared-sticky-locked`), or a team's note still sealed with an old key whose "Send to Hangar"
 * asks Hangar's question first (`shared-sticky-old-key`).
 */
const SHARED_STICKY =
  SCENE === "shared-sticky" || SCENE.startsWith("shared-sticky-calm")
    ? "open"
    : SCENE === "shared-sticky-locked"
      ? "locked"
      : SCENE === "shared-sticky-old-key"
        ? "team"
        : null;

/** The team note sealed with an old key in the team scenes. */
const OLD_KEY_NOTE = "7b2c3d4e-5f6a-4b7c-9d8e-0f1a2b3c4d5e";
/** A made-up recovery code of the right form; it opens nothing. */
const MOCK_CODE = "N7QK-3M2D-ZX8P-4RTW-9HJA-B6CE-5FGV-1YS0";
const SHARED_VERSION = "5".repeat(64);

/** A color as the notes carry it (typed, so a shared note's color reads as a `NoteColor`). */
function tone(color: NoteColor): NoteColor {
  return color;
}

const SHARED_NOTES = [
  {
    id: "6a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d",
    title: "Architecture decisions",
    color: tone("sky"),
    createdAt: ago(9 * DAY),
    updatedAt: ago(40 * MINUTE),
    text: lines(
      "# Architecture decisions",
      "",
      "Shared with everyone who has the atlas-web repository.",
      "",
      "## Rendering",
      "",
      "- Server side for the landing pages",
      "- The dashboard stays a single page app",
      "",
      "## Open questions",
      "",
      "- [ ] Cache the API answers at the edge?",
      "- [x] Drop the old image proxy",
    ),
  },
  {
    id: "7b2c3d4e-5f6a-4b7c-9d8e-0f1a2b3c4d5e",
    title: "Onboarding",
    color: tone("lemon"),
    createdAt: ago(20 * DAY),
    updatedAt: ago(DAY + 2 * HOUR),
    text: lines("# Onboarding", "", "1. Clone the repository", "2. Run `make setup`"),
  },
  {
    id: "8c3d4e5f-6a7b-4c8d-8e9f-1a2b3c4d5e6f",
    title: "Release train",
    color: tone("rose"),
    createdAt: ago(30 * DAY),
    updatedAt: ago(4 * DAY),
    text: lines("# Release train", "", "Every second Friday."),
  },
];

/** The team notes of atlas-api and orbit-docs in the README's team scene (`team`). */
const OTHER_TEAM_NOTES: Readonly<Record<string, unknown[]>> = {
  [FOLDER_KEYS[ATLAS_API] ?? ""]: [
    {
      id: "9d4e5f6a-7b8c-4d9e-8f0a-2b3c4d5e6f7a",
      title: "API conventions",
      color: tone("lilac"),
      createdAt: ago(40 * DAY),
      updatedAt: ago(3 * HOUR),
      oldKey: false,
    },
    {
      id: "0e5f6a7b-8c9d-4e0f-9a1b-3c4d5e6f7a8b",
      title: "On-call rotation",
      color: tone("peach"),
      createdAt: ago(60 * DAY),
      updatedAt: ago(2 * DAY),
      oldKey: false,
    },
  ],
  [FOLDER_KEYS[ORBIT_DOCS] ?? ""]: [
    {
      id: "1f6a7b8c-9d0e-4f1a-8b2c-4d5e6f7a8b9c",
      title: "Style guide",
      color: tone("mint"),
      createdAt: ago(80 * DAY),
      updatedAt: ago(5 * DAY),
      oldKey: false,
    },
  ],
};

function sharedState(args: Args): unknown {
  if (SHARED_SCENE === "teamAll") {
    return {
      state: "teamUnlocked",
      save: "ok",
      uncommitted: 0,
      ignored: false,
      unreadable: 0,
      resolved: [],
    };
  }
  if (SHARED_SCENE === "teamLevel") {
    if (args.folderKey === FOLDER_KEYS[ATLAS_API]) {
      return { state: "team", reason: "hangarNotRunning" };
    }
    if (args.folderKey !== FOLDER_KEYS[ATLAS_WEB]) return { state: "unavailable" };
    return {
      state: "teamUnlocked",
      save: "ok",
      uncommitted: 0,
      ignored: false,
      unreadable: 0,
      resolved: [],
    };
  }
  if (args.folderKey !== FOLDER_KEYS[ATLAS_WEB] || SHARED_SCENE === null) {
    return { state: "unavailable" };
  }
  if (SHARED_SCENE === "off") return { state: "off" };
  if (SHARED_SCENE === "locked") return { state: "locked", reason: "needsCode" };
  if (SHARED_SCENE === "changed") return { state: "changed", vault: "0a".repeat(16) };
  if (SHARED_SCENE === "teamOff") return { state: "team", reason: "hangarNotRunning" };
  if (SHARED_SCENE === "team") {
    return {
      state: "teamUnlocked",
      save: "renewing",
      uncommitted: 0,
      ignored: false,
      unreadable: 0,
      resolved: [],
    };
  }
  return { state: "unlocked", uncommitted: 2, ignored: false, unreadable: 0, resolved: [] };
}

/**
 * The Team level's read-only overview of a folder (`shared_team_overview`): in the team level
 * scene atlas-web's team notes open and atlas-api's waiting for Hangar, else no team's notes.
 */
function teamOverview(args: Args): unknown {
  if (SHARED_SCENE === "teamAll") {
    const key = typeof args.folderKey === "string" ? args.folderKey : "";
    const notes = key === FOLDER_KEYS[ATLAS_WEB] ? sharedRows() : OTHER_TEAM_NOTES[key];
    if (notes === undefined) return { state: "notTeam" };
    return { state: "teamUnlocked", save: "ok", unreadable: 0, notes };
  }
  if (SHARED_SCENE !== "teamLevel") return { state: "notTeam" };
  if (args.folderKey === FOLDER_KEYS[ATLAS_API]) {
    return { state: "team", reason: "hangarNotRunning" };
  }
  if (args.folderKey !== FOLDER_KEYS[ATLAS_WEB]) return { state: "notTeam" };
  return { state: "teamUnlocked", save: "ok", unreadable: 0, notes: sharedRows() };
}

/** The rows of the shared notes as `shared_list` answers them. */
function sharedRows(): unknown[] {
  return SHARED_NOTES.map(({ text: _text, ...row }) => ({ ...row, oldKey: oldKey(row.id) }));
}

/** Whether `id` is still sealed with an old key: only in the team scenes, only one note. */
function oldKey(id: string): boolean {
  const team = SHARED_SCENE === "team" || SHARED_SCENE === "teamLevel" || SHARED_STICKY === "team";
  return team && id === OLD_KEY_NOTE;
}

/** The state of the shared sticky note's vault. */
function stickyState(): unknown {
  if (SHARED_STICKY === "locked") return { state: "locked", reason: "needsCode" };
  if (SHARED_STICKY === "team") {
    return {
      state: "teamUnlocked",
      save: "ok",
      uncommitted: 0,
      ignored: false,
      unreadable: 0,
      resolved: [],
    };
  }
  return { state: "unlocked", uncommitted: 0, ignored: false, unreadable: 0, resolved: [] };
}

/** The note of the shared sticky note: the architecture notes, or the team's old-key note. */
function stickyNote(): unknown {
  const id = SHARED_STICKY === "team" ? OLD_KEY_NOTE : SHARED_NOTES[0]?.id;
  const note = SHARED_NOTES.find((each) => each.id === id);
  if (!note) throw new Error("not-found");
  const { color, ...rest } = note;
  return {
    folderKey: FOLDER_KEYS[ATLAS_WEB],
    note: { ...rest, version: SHARED_VERSION, oldKey: oldKey(note.id) },
    color,
    onTop: false,
    seeThrough: false,
  };
}

function sharedNote(args: Args): unknown {
  const note = SHARED_NOTES.find((each) => each.id === args.id);
  if (!note) throw new Error("not-found");
  return { ...note, version: SHARED_VERSION, oldKey: oldKey(note.id) };
}

/**
 * The architecture notes as they were (ADR 0023): 35 minutes ago before the image proxy was
 * dropped, and three hours ago before a larger deletion took the hosting notes. In the team scene
 * the rows carry no line (each would cost Hangar a call), and the newer version is one Hangar
 * marks as sealed with an old key it never learned.
 */
const SHARED_VERSIONS: { row: VersionRow; text: string }[] = [
  {
    row: {
      id: `${String(ago(35 * MINUTE))}-e`,
      at: ago(35 * MINUTE),
      kind: "edit",
      bytes: 0,
      preview: null,
      same: false,
    },
    text: (SHARED_NOTES[0]?.text ?? "").replace(
      "- [x] Drop the old image proxy",
      lines("- [ ] Drop the old image proxy", "- [ ] Move the fonts to the CDN"),
    ),
  },
  {
    row: {
      id: `${String(ago(3 * HOUR))}-c`,
      at: ago(3 * HOUR),
      kind: "cut",
      bytes: 0,
      preview: null,
      same: false,
    },
    text: lines(
      SHARED_NOTES[0]?.text ?? "",
      "",
      "## Hosting",
      "",
      "- Two regions, one database primary",
      "- Preview deployments for every pull request",
    ),
  },
];

function sharedVersionsOf(args: Args): unknown {
  const note = SHARED_NOTES.find((each) => each.id === args.id);
  if (!note) throw new Error("not-found");
  const versions =
    note.id === SHARED_NOTES[0]?.id
      ? SHARED_VERSIONS.map(({ row, text }) => ({
          ...row,
          bytes: text.length,
          preview: SHARED_SCENE === "team" ? null : distinctLine(text, note.text),
        }))
      : [];
  return {
    title: note.title,
    text: note.text,
    version: SHARED_VERSION,
    onDesktop: false,
    enabled: true,
    versions,
  };
}

function sharedVersionText(args: Args): unknown {
  const found = SHARED_VERSIONS.findIndex(({ row }) => row.id === args.version);
  const version = SHARED_VERSIONS[found];
  if (!version) throw new Error("not-found");
  return { text: version.text, oldKey: SHARED_SCENE === "team" && found === 0 };
}

const sharedHandlers: Record<string, (args: Args) => unknown> = {
  shared_status: sharedState,
  shared_prepare: () => MOCK_CODE,
  shared_cancel: () => null,
  shared_copy_code: () => null,
  shared_save_code: () => ({ outcome: "cancelled" }),
  shared_enable: () => ({
    state: "unlocked",
    uncommitted: 1,
    ignored: false,
    unreadable: 0,
    resolved: [],
  }),
  // Every code is a typo here: the locked scene shows the calm answer below the field.
  shared_unlock: () => ({ outcome: "typo" }),
  shared_list: sharedRows,
  shared_team_overview: teamOverview,
  shared_team_level: () => null,
  shared_read: sharedNote,
  // Nothing is ever written: a save answers the version it had and changes nothing.
  shared_save: () => ({ outcome: "saved", version: SHARED_VERSION }),
  shared_trash: () => [],
  // A color is personal and kept nowhere here: the answer is the color asked for.
  shared_set_color: (args) => (isNoteColor(args.color) ? args.color : "lemon"),
  shared_search: (args) => sharedHits(typeof args.query === "string" ? args.query : ""),
  // Earlier versions (ADR 0023): listed and read; bringing one back answers the note unchanged.
  shared_versions: sharedVersionsOf,
  shared_read_version: sharedVersionText,
  shared_restore_version: sharedNote,
  shared_to_desktop: () => null,
  send_shared_to_hangar: () => ({ result: "waiting" }),
  // A shared sticky note: nothing is ever written, a look asked for is the look answered.
  shared_sticky_status: stickyState,
  shared_sticky_read: stickyNote,
  shared_sticky_save: () =>
    SAVE_WAITS ? new Promise(() => undefined) : { outcome: "saved", version: SHARED_VERSION },
  shared_sticky_rename: () => SHARED_VERSION,
  shared_sticky_set_look: (args) => {
    const change = asArgs(args.change);
    return {
      color: isNoteColor(change.color) ? change.color : "sky",
      onTop: change.kind === "onTop" && change.on === true,
      seeThrough: change.kind === "seeThrough" && change.on === true,
    };
  },
  shared_sticky_rolled: () => false,
  shared_sticky_roll: (args) => ({ rolledUp: args.rolledUp === true, saved: true }),
  shared_sticky_close: () => null,
  send_shared_sticky_to_hangar: () => ({ result: "waiting" }),
};

/** The shared notes of atlas-web the notes area's search finds while they are open. */
function sharedHits(query: string): unknown[] {
  const wanted = query.trim().toLowerCase();
  if (SHARED_SCENE !== "open" || wanted === "") return [];
  return SHARED_NOTES.filter((note) => `${note.title}\n${note.text}`.toLowerCase().includes(wanted))
    .sort(
      (a, b) =>
        Number(b.title.toLowerCase().includes(wanted)) -
          Number(a.title.toLowerCase().includes(wanted)) || b.updatedAt - a.updatedAt,
    )
    .map((note) => ({
      folderKey: FOLDER_KEYS[ATLAS_WEB],
      id: note.id,
      title: note.title,
      project: "atlas-web",
      excerpt: excerptOf(note.text),
      updatedAt: note.updatedAt,
      color: note.color,
    }));
}

// ---- Commands ----------------------------------------------------------------------------------

/** The files the import scenes leave out (ADR 0029), harmless names only. */
const IMPORT_PROBLEMS = [
  { path: "Archive/scan-notes.md", reason: "not-utf8" },
  { path: "Attachments/export.md", reason: "too-large" },
  { path: "Inbox/empty.md", reason: "empty" },
  { path: "Shared", reason: "link" },
];

const FOLDER_PREVIEW = {
  token: "0f1e2d3c4b5a69788796a5b4c3d2e1f0",
  folderName: "Vault",
  notes: 42,
  duplicates: 3,
  otherFiles: 12,
  cut: false,
  hints: {
    convertedLinks: 57,
    trimmedLinks: 12,
    keptLinks: 4,
    embeds: 9,
    clearedFrontMatter: 18,
  },
  problems: IMPORT_PROBLEMS,
  problemCount: IMPORT_PROBLEMS.length,
};

/** "Import from Sticky Notes" (ADR 0031): its problems name notes by their place, not files. */
const STICKY_PREVIEW = {
  token: "1f0e2d3c4b5a69788796a5b4c3d2e1f0",
  folderName: "plum.sqlite",
  notes: 18,
  duplicates: 2,
  otherFiles: 0,
  cut: false,
  hints: {
    convertedLinks: 0,
    trimmedLinks: 0,
    keptLinks: 0,
    embeds: 0,
    clearedFrontMatter: 0,
  },
  sticky: { deleted: 3, withImages: 2, cleaned: 0 },
  problems: [{ path: "#7", reason: "empty" }],
  problemCount: 1,
};

const DESK_SETS = [
  { id: "work", name: "Work", count: 4 },
  { id: "trip", name: "Trip planning", count: 2 },
];

const handlers: Record<string, (args: Args) => unknown> = {
  ...lockedHandlers(SCENE, SHOT_TIME),
  get_status: () => status,
  dictation_prefs: () => DICTATION_OFF,
  dictation_cancel: () => null,
  take_hub_requests: () => [],
  list_note_folders: () => [null, ATLAS_WEB, ATLAS_API, ORBIT_DOCS].map(folderInfo),
  list_notes: (args) => {
    const path = folderPath(args);
    return notesOf(path)
      .map((note, index) => row(path, note, index))
      .filter((each) => !each.archived);
  },
  list_archive: (args) => {
    const path = folderPath(args);
    return notesOf(path)
      .map((note, index) => row(path, note, index))
      .filter((each) => each.archived);
  },
  set_note_archived: (args) => {
    if (typeof args.id !== "string") throw new Error("invalid-id");
    if (args.archived === true) ARCHIVED.add(args.id);
    else ARCHIVED.delete(args.id);
    return args.archived === true;
  },
  search_notes: () => [],
  read_note: (args) => {
    const path = folderPath(args);
    const note = notesOf(path).find((each) => each.id === args.id);
    if (!note) throw new Error("not-found");
    return opened(path, note);
  },
  get_sticky: () => {
    if (PROJECT_STICKY) {
      const note = notesOf(ATLAS_WEB).find((each) => each.id === PROJECT_STICKY_ID);
      if (!note) throw new Error("not-found");
      return opened(ATLAS_WEB, note);
    }
    // The README's desktop has a second sticky note docked to the first: the window's label says
    // which one this frame shows (sticky.html).
    const note =
      (SCENE === "sticky" && PRIVATE.find((each) => LABEL.endsWith(`-${each.id}`))) || STICKY_NOTE;
    if (!note) throw new Error("not-found");
    return opened(null, note);
  },
  read_note_image: mockImage,
  read_note_thumbnail: mockThumbnail,
  read_sticky_image: mockImage,
  read_note_file: mockFile,
  read_sticky_file: mockFile,
  add_note_image: () => PASTED_PATH,
  add_sticky_image: () => PASTED_PATH,
  // Nothing is ever written: a save answers a new version and changes nothing.
  write_note: () => "v2",
  // The calm sticky note with text that is not saved (ADR 0064).
  write_sticky: () => {
    if (SAVE_WAITS) return new Promise(() => undefined);
    // The codes of the backend: another program changed the file, the disk refused.
    if (CALM_STATE === "outside") return Promise.reject("changed");
    if (SCENE.endsWith("-failed") || CALM_STATE === "failed") throw new Error("io");
    return "v2";
  },
  list_trash: () => [],
  // Desk sets (check scene sets): an update answers the same list, so the line with Undo shows.
  list_desk_sets: () => DESK_SETS,
  update_desk_set: () => DESK_SETS,
  get_settings: () => settings,
  set_settings: (args) => {
    const value = args.value;
    if (typeof value === "object" && value !== null) Object.assign(settings, value);
    const saved: Settings = {
      language: settings.language,
      theme: settings.theme,
      ...appearanceSettings(),
      newNoteColor: settings.newNoteColor,
      colorNames: settings.colorNames,
      look: settings.look,
      todayTemplate: settings.todayTemplate ?? "blank",
      ownColors: settings.ownColors ?? [],
    };
    return saved;
  },
  add_own_color: (args) => {
    const own = settings.ownColors ?? [];
    const color = args.color as CustomColor;
    if (!own.some((each) => each.color === color)) {
      settings.ownColors = [...own, { color, name: "" }];
    }
    return { ...settings };
  },
  update_own_color: (args) => {
    const next = { color: args.next as CustomColor, name: String(args.name ?? "") };
    settings.ownColors = (settings.ownColors ?? []).map((each) =>
      each.color === args.color ? next : each,
    );
    if (settings.newNoteColor === args.color) settings.newNoteColor = next.color;
    return { ...settings };
  },
  remove_own_color: (args) => {
    settings.ownColors = (settings.ownColors ?? []).filter((each) => each.color !== args.color);
    return { ...settings };
  },
  set_hub_on_top: (args) => args.onTop === true,
  set_sidebar_open: (args) => args.open !== false,
  set_card_mode: (args) => args.mode,
  set_note_text_size: (args) => args.size,
  set_sidebar_width: (args) => (typeof args.width === "number" ? args.width : 248),
  set_list_width: (args) => (typeof args.width === "number" ? args.width : null),
  set_last_project: (args) => (typeof args.folder === "string" ? args.folder : null),
  set_autostart: (args) => args.enabled === true,
  set_tray_labels: () => null,
  set_note_on_top: (args) => args.onTop === true,
  set_note_see_through: (args) => args.seeThrough === true,
  // The scenes of a window with tabs (ADR 0043): the sticky note is the first of them.
  note_tabs: () => ({
    onTop: false,
    tabs:
      SCENE.startsWith("tabs") || SCENE === "calm-tabs"
        ? [
            { tab: 1, title: STICKY_NOTE?.title ?? "", color: STICKY_NOTE?.color ?? "lemon" },
            { tab: 2, title: "Release checklist", color: "lemon", ...symbolFor("a1b2c3d4e5f6") },
            { tab: 3, title: "API ideas", color: "sky", ...symbolFor("b2c3d4e5f6a1") },
          ].map((each, at) => ({ ...each, active: at === 0, own: at === 0 }))
        : [],
  }),
  move_tab: () => null,
  note_rolled_up: () => false,
  set_note_rolled_up: (args) => ({ rolledUp: args.rolledUp === true, saved: true }),
  set_note_project_only: (args) => args.projectOnly === true,
  hidden_stickies: () =>
    SCENE === "project-hidden" || SCENE === "program-hidden"
      ? [
          {
            folderKey: folderKeyOf(ATLAS_WEB),
            id: PROJECT_STICKY_ID,
            ...(SCENE === "program-hidden" && { program: "excel" }),
          },
        ]
      : [],
  // Notes pinned to a program (ADR 0052): made-up programs.
  open_programs: () => [
    { file: "excel.exe", name: "Microsoft Excel" },
    { file: "firefox.exe", name: "Firefox" },
    { file: "code.exe", name: "Visual Studio Code" },
  ],
  set_note_program: (args) => args.program,
  // The text in images (ADR 0051).
  image_text_status: () => "available",
  read_note_image_text: () => ({ status: "text", text: "Harbor 09:30" }),
  read_sticky_image_text: () => ({ status: "text", text: "Harbor 09:30" }),
  arrange_stickies: () => null,
  window_ready: () => null,
  search_settings: () => {
    const look: SearchLook = {
      language: settings.language,
      theme: settings.theme,
      ...appearanceSettings(),
      look: settings.look,
    };
    return look;
  },
  quick_search: (args) => quickHits(typeof args.query === "string" ? args.query : ""),
  // Opening or closing changes nothing here: the scene shows the window as it stands.
  open_search_hit: () => null,
  close_search: () => null,
  set_quick_search_shortcut: (args) => {
    const choice = args.choice;
    if (choice === "off" || choice === "win-alt-f" || choice === "win-shift-alt-f") {
      settings.quickSearchShortcut = choice;
      settings.quickSearchShortcutState = choice === "off" ? "off" : "active";
    }
    return {
      quickSearchShortcut: settings.quickSearchShortcut ?? "win-alt-f",
      quickSearchShortcutState: settings.quickSearchShortcutState ?? "active",
    };
  },
  set_clipboard_note_shortcut: (args) => {
    const choice = args.choice;
    if (choice === "off" || choice === "win-alt-v" || choice === "win-shift-alt-v") {
      settings.clipboardNoteShortcut = choice;
      settings.clipboardNoteShortcutState = choice === "off" ? "off" : "active";
    }
    return {
      clipboardNoteShortcut: settings.clipboardNoteShortcut ?? "win-alt-v",
      clipboardNoteShortcutState: settings.clipboardNoteShortcutState ?? "active",
    };
  },
  set_inbox_shortcut: (args) => {
    const choice = args.choice;
    if (choice === "off" || choice === "win-alt-i" || choice === "win-shift-alt-i") {
      settings.inboxShortcut = choice;
      settings.inboxShortcutState = choice === "off" ? "off" : "active";
    }
    return {
      inboxShortcut: settings.inboxShortcut ?? "off",
      inboxShortcutState: settings.inboxShortcutState ?? "off",
    };
  },
  set_note_inbox: (args) => args.inbox === true,
  set_new_note_shortcut: (args) => {
    const choice = args.choice;
    if (choice === "off" || choice === "win-alt-n" || choice === "win-shift-alt-n") {
      settings.newNoteShortcut = choice;
      settings.newNoteShortcutState = choice === "off" ? "off" : "active";
    }
    const view: ShortcutView = {
      newNoteShortcut: settings.newNoteShortcut ?? "win-alt-n",
      newNoteShortcutState: settings.newNoteShortcutState ?? "active",
    };
    return view;
  },
  hub_memory: () => null,
  remember_hub: () => null,
  // Text snippets, clean up and "show again later" (ADR 0072 to 0074), for their check scenes.
  list_snippets: () => ({
    newer: false,
    snippets: TOOLS_SCENE
      ? [
          { id: "s1", key: "gruss", text: "Viele Grüße\nAlex" },
          { id: "s2", key: "gruesse-lang", text: "Mit freundlichen Grüßen und bis bald" },
          { id: "s3", key: "termin", text: "Termin am {{date}} um {{time}}: {{cursor}}" },
        ]
      : [],
  }),
  see_note_snooze: () => null,
  set_note_snooze: () => null,
  cleanup_cancel: () => null,
  cleanup_scan: () => ({
    cut: false,
    cancelled: false,
    empty: [
      cleanupNote("e1", "Neue Notiz", { preview: "" }),
      cleanupNote("e2", "Ideen", { preview: "", color: "mint", pinned: true }),
    ],
    duplicates: [
      [
        cleanupNote("d1", "Einkauf", { updatedAt: ago(2 * DAY), color: "sky" }),
        cleanupNote("d2", "Einkauf (Kopie)", { updatedAt: ago(40 * DAY), tasks: true }),
      ],
    ],
    old: [
      cleanupNote("o1", "Umzug 2025", {
        updatedAt: ago(400 * DAY),
        color: "lilac",
        files: true,
        linked: true,
      }),
      cleanupNote("o2", "Steuerunterlagen und was noch fehlt, Stand Frühjahr", {
        updatedAt: ago(300 * DAY),
        opened: "2026-02-03",
        color: "coral",
        reminder: true,
      }),
    ],
  }),
  // Saved searches (ADR 0061), only in their own scenes, so the README's images stay as they are.
  list_saved_searches: () =>
    SCENE.startsWith("list-")
      ? [
          { id: "d1a2b3c4-0000-4000-8000-000000000001", name: "Open tasks", query: "has:tasks" },
          { id: "d1a2b3c4-0000-4000-8000-000000000002", name: "Pinned", query: "is:pinned" },
        ]
      : [],
  set_list_sort: (args) => args.sort,
  list_categories: () => CATEGORIES,
  // Categories live in memory only, for as long as the page is open.
  create_category: (args) => {
    const category: Category = {
      id: `c1a2b3c4-0000-4000-8000-${String(nextCategory++).padStart(12, "0")}`,
      name: typeof args.name === "string" ? args.name : "New category",
      color: isNoteColor(args.color) ? args.color : "lemon",
    };
    CATEGORIES.push(category);
    return category;
  },
  update_category: (args) => {
    const category = CATEGORIES.find((each) => each.id === args.id);
    if (!category) throw new Error("not-found");
    if (typeof args.name === "string") category.name = args.name;
    if (isNoteColor(args.color)) category.color = args.color;
    return category;
  },
  move_category: (args) => {
    const from = CATEGORIES.findIndex((each) => each.id === args.id);
    const to = typeof args.to === "number" ? args.to : from;
    if (from < 0) throw new Error("not-found");
    const [moved] = CATEGORIES.splice(from, 1);
    if (moved) CATEGORIES.splice(Math.max(0, Math.min(to, CATEGORIES.length)), 0, moved);
    return CATEGORIES;
  },
  delete_category: (args) => {
    const position = CATEGORIES.findIndex((each) => each.id === args.id);
    const [category] = position < 0 ? [] : CATEGORIES.splice(position, 1);
    if (!category) throw new Error("not-found");
    const members = Object.keys(MEMBERS)
      .filter((note) => categoriesOf(note).includes(category.id))
      .map((note) => {
        setMember(note, category.id, false);
        return { scope: GENERAL_KEY, note };
      });
    const deleted: DeletedCategory = { category, position, members };
    takenAway.push(deleted);
    return deleted;
  },
  restore_category: (args) => {
    const id = field(field(args.deleted, "category"), "id");
    const deleted = takenAway.find((each) => each.category.id === id);
    if (!deleted) throw new Error("not-found");
    CATEGORIES.splice(deleted.position, 0, deleted.category);
    for (const { note } of deleted.members) setMember(note, deleted.category.id, true);
    return deleted.category;
  },
  set_note_category: (args) =>
    typeof args.id === "string" && typeof args.category === "string"
      ? setMember(args.id, args.category, args.member === true)
      : [],
  set_note_color: (args) => args.color,
  set_note_pinned: (args) => {
    if (typeof args.id !== "string") throw new Error("invalid-id");
    if (args.pinned === true) PINNED.add(args.id);
    else PINNED.delete(args.id);
    return args.pinned === true;
  },
  change_notes: (args) => {
    const notes: unknown[] = Array.isArray(args.notes) ? args.notes : [];
    // The progress scene looks at an action that is still running.
    if (SCENE.startsWith("selection-progress")) return new Promise(() => undefined);
    return notes.map(() => null);
  },
  set_note_cards: (args) => {
    const cards: unknown[] = Array.isArray(args.cards) ? args.cards : [];
    for (const each of cards) {
      if (typeof each !== "object" || each === null || !("id" in each) || !("card" in each)) {
        throw new Error("invalid");
      }
      if (typeof each.id !== "string") throw new Error("invalid-id");
      if (each.card === null) CARDS.delete(each.id);
      else if (isCardPlace(each.card)) CARDS.set(each.id, each.card);
      else throw new Error("invalid");
    }
    return null;
  },
  // No note of the day yet: "Today" starts its draft, titled with the shot's date.
  find_today_note: () => null,
  create_today_note: (args) => ({
    existed: false,
    note: opened(null, {
      id: "d0d1d2d3d4d5",
      title: typeof args.title === "string" ? args.title : "Today",
      color: settings.newNoteColor,
      updatedAt: SHOT_TIME,
      text: "",
    }),
  }),
  project_branch: (args) => (folderPath(args) === ATLAS_WEB ? BRANCH : null),
  // No note of the branch yet: the button starts its draft, titled with the branch.
  find_branch_note: (args) =>
    folderPath(args) === ATLAS_WEB && BRANCH !== null
      ? {
          ...BRANCH,
          note: BRANCH_HAS_NOTE ? { path: ATLAS_WEB, id: BRANCH_NOTE_ID, onDesktop: false } : null,
        }
      : null,
  create_branch_note: (args) => ({
    existed: false,
    note: opened(folderPath(args), {
      id: BRANCH_NOTE_ID,
      title: typeof args.branch === "string" ? args.branch : "branch",
      color: settings.newNoteColor,
      updatedAt: SHOT_TIME,
      text: "",
    }),
  }),
  list_templates: () => TEMPLATES,
  save_template: () => {
    const template: Template = {
      id: `7e3a1c2b-0000-4000-8000-${String(TEMPLATES.length + 1).padStart(12, "0")}`,
      name: "Saved note",
      text: "",
    };
    TEMPLATES.push(template);
    return template;
  },
  rename_template: (args) => {
    const template = TEMPLATES.find((each) => each.id === args.id);
    if (!template) throw new Error("not-found");
    if (typeof args.name === "string") template.name = args.name;
    return template;
  },
  delete_template: (args) => {
    const position = TEMPLATES.findIndex((each) => each.id === args.id);
    const [template] = position < 0 ? [] : TEMPLATES.splice(position, 1);
    if (!template) throw new Error("not-found");
    deletedTemplates.push({ template, position });
    const deleted: DeletedTemplate = { id: template.id, position };
    return deleted;
  },
  restore_template: (args) => {
    const index = deletedTemplates.findIndex((each) => each.template.id === args.id);
    const [kept] = index < 0 ? [] : deletedTemplates.splice(index, 1);
    if (!kept) throw new Error("not-found");
    TEMPLATES.splice(kept.position, 0, kept.template);
    return kept.template;
  },
  note_titles: () => linkTargets(),
  note_backlinks: (args) => backlinksOf(folderPath(args), args.id),
  open_tasks: (args) => {
    const folders = Array.isArray(args.folders) ? args.folders : [];
    return openTasksOf(folders.map((folder) => folderPath({ folder })));
  },
  // `has:tasks` in a search (ADR 0025): the notes of the scopes with an open task.
  notes_with_open_tasks: (args) => {
    const folders = Array.isArray(args.folders) ? args.folders : [];
    const { notes } = openTasksOf(folders.map((folder) => folderPath({ folder })));
    return { notes: notes.map(({ folderKey, id }) => ({ folderKey, id })), cut: false };
  },
  // A tick answers a new version and changes nothing: the scene shows the box ticked in the list.
  set_task_done: () => "v2",
  create_linked_note: (args) => ({
    existed: false,
    note: opened(folderPath(args), {
      id: "e9e8e7e6e5e4",
      title: typeof args.title === "string" ? args.title : "New note",
      color: settings.newNoteColor,
      updatedAt: SHOT_TIME,
      text: "",
    }),
  }),
  list_versions: (args) => versionsOf(args),
  read_version: (args) => {
    const found = RELEASE_VERSIONS.find(({ row }) => row.id === args.version);
    if (!found) throw new Error("not-found");
    return found.text;
  },
  versions_summary: () => ({ count: RELEASE_VERSIONS.length, bytes: 2_400 }),
  set_keep_versions: (args) => {
    settings.keepVersions = args.enabled !== false;
    return settings.keepVersions;
  },
  // Writes that no scene makes: they answer as the backend would and change nothing.
  restore_version: () => {
    throw new Error("changed");
  },
  delete_versions: () => 0,
  show_versions: () => null,
  print_sticky: () => null,
  rename_note: () => ({ relinked: 0, skipped: 0 }),
  delete_note: () => true,
  restore_note: () => "v1",
  to_desktop: () => null,
  from_desktop: () => null,
  close_note: () => null,
  export_note: () => null,
  reveal_note: () => null,
  reveal_notes_folder: () => null,
  copy_note: () => null,
  copy_text: () => null,
  open_hub: () => null,
  create_note: (args) => newNote(folderPath(args)),
  new_sticky: () => newNote(null),
  note_flushed: () => null,
  // Hangar is installed, Hangar Drive is not: the settings show both buttons ("Open" and "Learn
  // more"). Starting or opening a page changes nothing here.
  family_apps: () => [
    { app: "hangar", installed: true },
    { app: "hangar-drive", installed: false },
    { app: "hangar-backup", installed: false },
  ],
  open_family_app: () => null,
  open_family_page: () => null,
  // "Send to Hangar": four made-up agent sessions, the active one first, as the backend sorts
  // them. In its scenes "API ideas" and the sticky note wait in Hangar already; a send is taken
  // and changes nothing.
  hangar_installed: () => true,
  // The chat in a note (ADR 0050), in the check scenes named `chat-...`: made-up models and an
  // answer built from the text the window sends.
  chat_models: () =>
    SCENE.startsWith("chat-off") ? { status: "unavailable", reason: "unreachable" } : chatOffer(),
  chat_start: (args) => {
    chatText = String(field(args.ask, "text") ?? "");
    return SCENE.startsWith("chat-consent")
      ? { status: "consent", key: "cloud:OpenRouter", source: "OpenRouter", network: false }
      : { status: "started" };
  },
  chat_next: () => (SCENE.startsWith("ask") ? ASK_ANSWER : chatNext()),
  // "Ask your notes" (ADR 0070): made-up passages; a scene named "review" goes to a cloud model.
  ask_prepare: () => {
    if (SCENE.startsWith("ask-nothing")) return { status: "nothing", partial: false };
    if (SCENE.startsWith("ask-error")) return { status: "unavailable", reason: "unreachable" };
    return { status: "ready", ...askPreview([]) };
  },
  ask_exclude: (args) => askPreview(Array.isArray(args.excluded) ? args.excluded : []),
  ask_start: () =>
    SCENE.startsWith("ask-message") ? { status: "busy", retryMs: null } : { status: "started" },
  ask_reset: () => null,
  chat_cancel: () => null,
  hangar_sessions: () => ({
    status: "ok",
    sessions: [
      {
        id: 3,
        title: "Refactor the parser",
        program: "claude",
        folderName: "atlas-web",
        state: "working",
        active: true,
      },
      {
        id: 5,
        title: "Write the release notes",
        program: "codex",
        folderName: "orbit-docs",
        state: "waiting",
        active: false,
      },
      { id: 8, title: "", program: "gemini", folderName: null, state: "idle", active: false },
      {
        id: 9,
        title: "Move the orders endpoints to cursor based paging and update the docs",
        program: "claude",
        folderName: "atlas-api",
        state: "starting",
        active: false,
      },
    ],
  }),
  hangar_waiting: () =>
    TO_HANGAR
      ? [
          { folderKey: GENERAL_KEY, id: "b2c3d4e5f6a1" },
          { folderKey: GENERAL_KEY, id: "e5f6a1b2c3d4" },
        ]
      : [],
  send_note_to_hangar: () => ({ result: "waiting" }),
  send_sticky_to_hangar: () => ({ result: "waiting" }),
  // "Import notes" (ADR 0029): the folder dialog "chose" a vault; its preview and the run.
  import_preview: (args) => (args.source === "sticky" ? STICKY_PREVIEW : FOLDER_PREVIEW),
  import_run: () =>
    IMPORT_RUNNING
      ? new Promise<never>(() => undefined)
      : {
          created: 41,
          total: 42,
          duplicates: 3,
          cancelled: false,
          problems: [
            ...IMPORT_PROBLEMS,
            { path: "Journal/2026-11-30.md", reason: "not-saved" },
          ].sort((a, b) => a.path.localeCompare(b.path)),
          problemCount: IMPORT_PROBLEMS.length + 1,
        },
  import_cancel: () => null,
  // Help > "Third-party licenses" (ADR 0026): the repository's own generated file.
  third_party_notices: () => thirdPartyNotices,
  // The app's own updates (ADR 0014): this build updates itself and is the latest, but in the
  // scenes of the "Update" button; a check finds nothing new and an installation never starts.
  update_status: () => ({
    enabled: true,
    current: APP_VERSION,
    lastCheckMs: ago(2 * HOUR),
    ...(SCENE.startsWith("update-button")
      ? { phase: "available", version: "0.11.0-300" }
      : { phase: "upToDate" }),
  }),
  check_update: () => ({
    enabled: true,
    current: APP_VERSION,
    lastCheckMs: ago(0),
    phase: "upToDate",
  }),
  install_update: () => {
    throw new Error("update-none");
  },
  set_update_checks: (args) => {
    settings.updateChecks = args.enabled !== false;
    return settings.updateChecks;
  },
  drive_sync_status: () => {
    // Without Hangar Drive, as an older backend answers: the frontend shows nothing of it.
    if (!DRIVE) throw new Error("unknown command");
    return driveView();
  },
  ...sharedHandlers,
};

const askSource = (
  n: number,
  title: string,
  project: string | null,
  matched: string[],
  ...passages: string[]
) => ({
  n,
  folderKey: GENERAL_KEY,
  path: null,
  id: `ask-${String(n)}`,
  title,
  project,
  archived: false,
  passages: passages.map((text, index) => ({ line: index * 4, text })),
  cut: SCENE !== "ask" && n === 1,
  matched,
});

const ASK_FEW = [
  askSource(
    1,
    "Release checklist",
    null,
    ["release"],
    // As the app sends it: a short note whole. The check scenes show one that was shortened.
    ...(SCENE === "ask"
      ? [RELEASE_CHECKLIST]
      : [
          "Version **2.4.0** of atlas-web, planned for Friday morning.",
          "- [ ] Test the [[Deploy steps]] @2026-12-10\n- [ ] Tag the release @2026-12-11",
        ]),
  ),
  askSource(
    2,
    "Deploy steps",
    "atlas-web",
    ["release"],
    "- [ ] Error tracking gets the release @2026-12-10",
  ),
  askSource(
    3,
    "Weekly sync",
    null,
    ["release"],
    "- [ ] Walk the team through the [[Release checklist]]",
  ),
];

/** "many" scenes: the eight notes a question takes at most. */
const ASK_SOURCES = SCENE.startsWith("ask-many")
  ? [
      ...ASK_FEW,
      ...[
        "Performance budget",
        "Bug triage",
        "Design review",
        "Schema changes",
        "Load test notes",
      ].map((title, index) =>
        askSource(
          index + 4,
          title,
          null,
          ["release"],
          "Has to be checked again before the release.",
        ),
      ),
    ]
  : ASK_FEW;

function askPreview(excluded: unknown[]) {
  const cloud = /^ask-(review|many|message)/.test(SCENE);
  const sources = ASK_SOURCES;
  return {
    token: 1 + excluded.length,
    sources,
    excluded,
    messages: [
      { role: "system", content: "You answer a person's question from excerpts of their notes." },
      {
        role: "user",
        content: sources
          .filter((source) => !excluded.includes(source.n))
          .map((source) => `${source.title}\n${source.passages.map((p) => p.text).join("\n")}`)
          .join("\n\n"),
      },
    ],
    turns: 0,
    more: 2,
    partial: false,
    provider: cloud ? "Claude" : "Ollama",
    cloud,
    network: false,
  };
}

const ASK_ANSWER = {
  state: "done",
  end: "finished",
  code: null,
  reply:
    "Two steps are open: test the deploy steps today and tag the release on Friday [1]. " +
    "Error tracking still has to get the release [2], and the team wants a walk through the " +
    "checklist [3].",
  text: null,
  incomplete: false,
  unchanged: false,
  nothing: null,
  lost: { images: 0, links: 0, tasks: 0, ticks: 0, code: 0, shrunk: false, added: [], more: 0 },
};

type ChatRow = Record<string, unknown> & { id: string };

const chatModel = (
  provider: string,
  source: string,
  name: string,
  more: Record<string, unknown> = {},
): ChatRow => ({
  id: `${provider}/${name}`,
  name,
  source,
  place: ["ollama", "lmstudio"].includes(provider) ? "local" : "cloud",
  network: false,
  target: "t",
  provider,
  recommended: true,
  efforts: [],
  ...more,
});

const ALL_EFFORTS = ["low", "medium", "high", "xhigh", "max"];

/** What a Hangar without `chat/catalog` offers: a short list, no levels, everybody ready. */
const CHAT_SHORT = [
  chatModel("ollama", "Ollama", "qwen3:8b", { fit: "good" }),
  chatModel("ollama", "Ollama", "gemma3:12b", { fit: "slower" }),
  chatModel("claude", "Claude", "Claude Haiku"),
  chatModel("openrouter", "OpenRouter", "Google: Gemini 3.5 Flash Lite"),
];

/** Every model of a made-up catalog; a few hundred behind "All models" of OpenRouter. */
const CHAT_MODELS = [
  ...CHAT_SHORT.slice(0, 2),
  chatModel("ollama", "Ollama", "llama3.3:70b", { network: true }),
  chatModel("claude", "Claude", "Claude Sonnet", {
    efforts: ALL_EFFORTS,
    defaultEffort: "medium",
  }),
  chatModel("claude", "Claude", "Claude Opus", { efforts: ALL_EFFORTS }),
  chatModel("claude", "Claude", "Claude Haiku"),
  chatModel("openrouter", "OpenRouter", "OpenAI: GPT Latest", { efforts: ["low", "high", "max"] }),
  chatModel("openrouter", "OpenRouter", "Google: Gemini Flash Latest"),
  chatModel("openrouter", "OpenRouter", "Mistral: Large Latest"),
  ...Array.from({ length: 412 }, (_, index) =>
    chatModel(
      "openrouter",
      "OpenRouter",
      `${["Aurora", "Basalt", "Cobalt", "Drift", "Ember"][index % 5] ?? ""}: Model ${String(index + 1)}${index % 7 === 0 ? " with a rather long name for a small window" : ""}`,
      { recommended: false },
    ),
  ),
];

const CHAT_PROVIDERS = [
  ["ollama", "Ollama", "local", "ready"],
  ["claude", "Claude", "cloud", "ready"],
  ["openrouter", "OpenRouter", "cloud", "ready"],
  ["lmstudio", "LM Studio", "local", "notRunning"],
  ["openai", "OpenAI", "cloud", "signIn"],
  ["codex", "Codex CLI", "cloud", "unsupported"],
  ["jan", "Jan", "local", "notInstalled"],
].map(([id, name, place, state]) => ({ id, name, place, state }));

/** The model in use by check scene; without one the chat takes the first on this computer. */
const CHAT_CHOSEN: readonly (readonly [string, string])[] = [
  ["models", "claude/Claude Sonnet"],
  ["chat-levels", "claude/Claude Sonnet"],
  ["chat-cloud", "claude/Claude Sonnet"],
  ["chat-standard", "claude/Claude Opus"],
  ["chat-consent", "openrouter/OpenAI: GPT Latest"],
  ["chat-network", "ollama/llama3.3:70b"],
  ["chat-selection", "ollama/llama3.3:70b"],
  ["ask-review", "claude/Claude Sonnet"],
  ["ask-many", "claude/Claude Sonnet"],
  ["ask-message", "claude/Claude Sonnet"],
];

/** The models by check scene (run.mjs, chatScenes). */
function chatOffer() {
  const none = SCENE.startsWith("chat-none");
  const short = SCENE.startsWith("chat-short");
  return {
    status: "ok",
    models: none ? [] : short ? CHAT_SHORT : CHAT_MODELS,
    providers: none
      ? CHAT_PROVIDERS.map((each) =>
          each.state === "ready"
            ? { ...each, state: each.place === "local" ? "notRunning" : "signIn" }
            : each,
        )
      : short
        ? CHAT_PROVIDERS.slice(0, 3)
        : CHAT_PROVIDERS,
    complete: true,
    truncated: !none && !short,
    chosen: CHAT_CHOSEN.find(([scene]) => SCENE.startsWith(scene))?.[1] ?? null,
    consents: [],
    efforts: {},
  };
}

let chatText = "";
let chatPolls = 0;

/** The last two lines of the note rewritten as tasks; in "writing" scenes the answer stays open. */
function chatNext(): unknown {
  const lines = chatText.trimEnd().split("\n");
  const kept = lines.slice(0, -2);
  const added = ["- [ ] Send the offer to the team", "- [ ] Book the meeting room for Thursday"];
  let next = [...kept, ...added].join("\n");
  // Over a table (chat-table): a row in the middle changed and one put in behind it.
  if (SCENE.startsWith("chat-table")) {
    next = chatText.replace("| Stove | Kim |", "| Stove and gas | Robin |\n| Chairs | Kim |");
  }
  if (SCENE.startsWith("chat-writing")) {
    chatPolls += 1;
    if (chatPolls > 1) return new Promise<never>(() => undefined);
    return { state: "writing", reply: "", thinking: false, text: [...kept, added[0]].join("\n") };
  }
  if (SCENE.startsWith("chat-thinking")) {
    chatPolls += 1;
    if (chatPolls > 1) return new Promise<never>(() => undefined);
    return { state: "writing", reply: "", thinking: true, text: null };
  }
  const failed = SCENE.startsWith("chat-error");
  const lossy = SCENE.startsWith("chat-lost");
  return {
    state: "done",
    end: failed ? "failed" : "finished",
    code: failed ? "rate-limited" : null,
    reply: failed ? "" : "Done: turned the last points into two tasks.",
    text: failed ? null : next,
    incomplete: false,
    unchanged: false,
    nothing: null,
    lost: {
      images: lossy ? 1 : 0,
      links: lossy ? 2 : 0,
      tasks: 0,
      ticks: 0,
      code: 0,
      shrunk: lossy,
      added: lossy ? ["https://example.org/plan"] : [],
    },
  };
}

const callbacks = new Map<number, (value: unknown) => void>();
let nextCallback = 1;

/** The field `key` of `value` if it is an object, otherwise undefined. */
function field(value: unknown, key: string): unknown {
  return asArgs(value)[key];
}

function asArgs(value: unknown): Args {
  return typeof value === "object" && value !== null ? { ...value } : {};
}

window.__TAURI_INTERNALS__ = {
  metadata: {
    currentWindow: { label: LABEL },
    currentWebview: { label: LABEL, windowLabel: LABEL },
  },
  transformCallback(fn: (value: unknown) => void): number {
    const id = nextCallback++;
    callbacks.set(id, fn);
    return id;
  },
  unregisterCallback(id: number): void {
    callbacks.delete(id);
  },
  convertFileSrc: (path: string) => path,
  invoke(cmd: string, args: unknown): Promise<unknown> {
    // Only the locked notes' events are ever sent (lockedMock.ts); any other listener needs an id.
    if (cmd === "plugin:event|listen") {
      const handler = callbacks.get(Number(field(args, "handler")));
      const event = field(args, "event");
      if (handler && typeof event === "string") listenLocked(event, handler);
      return Promise.resolve(nextCallback++);
    }
    if (cmd.startsWith("plugin:")) return Promise.resolve(null);
    const handler = handlers[cmd];
    if (!handler) {
      console.warn(`readme-shots: unmocked command ${cmd}`);
      return Promise.resolve(null);
    }
    try {
      return Promise.resolve(handler(asArgs(args)));
    } catch (error) {
      return Promise.reject(error instanceof Error ? error.message : String(error));
    }
  },
};
window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };

export {};
