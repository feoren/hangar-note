// The locked notes of the harness (ADR 0053): invented notes, a made-up code, and a state per check
// scene, whose name says it (`locked-<state>`, run.mjs). Answers as src/lockedNotes.ts reads them.

type Args = Record<string, unknown>;

const HOME = "a1b2c3d4";
const FORMER = "e5f6a7b8";
const VERSION = "0".repeat(64);
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
/** Not a code of anything: eight groups in the shape of one. */
const CODE = "7QKM-4F2T-WX9D-H3NP-6RBC-Y8JZ-2VGA-5SE4";

const listeners = new Map<string, Set<(event: unknown) => void>>();

export function listenLocked(event: string, handler: (event: unknown) => void): void {
  if (!event.startsWith("locked-")) return;
  const known = listeners.get(event) ?? new Set();
  known.add(handler);
  listeners.set(event, known);
}

const send = (event: string) => {
  for (const handler of listeners.get(event) ?? []) handler({ event, id: 0, payload: null });
};

export function lockedHandlers(
  scene: string,
  now: number,
): Record<string, (args: Args) => unknown> {
  // `<state>` alone, without the narrow window's ending.
  const state = scene.startsWith("locked-")
    ? scene.slice(7).replace(/-(narrow|find|calm.*|long.*)$/, "")
    : "list";
  const setUpScene = ["intro", "code", "check", "hello", "unconfirmed", "elsewhere"].includes(
    state,
  );
  const startsOpen = [
    "empty",
    "note",
    "menu",
    "versions",
    "trash",
    "news",
    "read-only",
    "older",
    "failed",
    "covered",
    "ask",
    "sticky-open",
    "sticky-other",
    "sticky-gone",
  ].includes(state);
  let session: number | null = startsOpen ? 1 : null;
  // A person new to the app (ADR 0064) has no locked notes either.
  let ready = !setUpScene && !scene.startsWith("intro");

  // An open sticky note with more text than its window shows, with or without a notice.
  const long = scene.startsWith("locked-sticky-open-long");
  const text = (
    scene === "locked"
      ? // The README's scene: enough text to look like a note in use.
        [
          "# Router at home",
          "",
          "The network is called **Lighthouse**.",
          "",
          "## When it stops working",
          "",
          "- Pull the plug and wait ten seconds",
          "- Plug it in and wait for the green light",
          "- Still nothing? Call the provider",
          "",
          "## Visitors",
          "",
          "Guests get the second network. The card is in the *blue folder*.",
        ]
      : [
          "Router at home",
          "",
          "- Name: Lighthouse",
          "- The word is on the card in the blue folder",
          "",
          "Guests get the second network. Restart it when the lamp blinks.",
        ]
  ).join("\n");
  const rows =
    state === "empty"
      ? []
      : [
          [
            "b1c2d3e4-0000-4000-8000-b1c2d3e4f5a6",
            "Router at home",
            20 * MINUTE,
            "sky",
            "current",
            false,
          ],
          [
            "c2d3e4f5-0000-4000-8000-c2d3e4f5a6b1",
            "Present for Mia",
            3 * HOUR,
            "rose",
            "current",
            false,
          ],
          [
            "d3e4f5a6-0000-4000-8000-d3e4f5a6b1c2",
            "Bank appointment",
            2 * DAY,
            "mint",
            "older",
            false,
          ],
          [
            "e4f5a6b1-0000-4000-8000-e4f5a6b1c2d3",
            "Letter to myself",
            9 * DAY,
            "lilac",
            "current",
            true,
          ],
        ].map(([id, title, age, color, freshness, onDesktop]) => ({
          id,
          title,
          created: now - 30 * DAY,
          updated: now - Number(age),
          color,
          freshness: state === "older" || freshness === "current" ? freshness : "current",
          onDesktop,
        }));
  const left = { links: 2, images: 0, unclearTrash: 1, setAside: 0, versions: 0 };
  const move = (journal: string, way: string, vault: string, outcome: unknown) => ({
    journal,
    way,
    scope: "general",
    note: "f5a6b1c2-0000-4000-8000-f5a6b1c2d3e4",
    locked: "a6b1c2d3-0000-4000-8000-a6b1c2d3e4f5",
    vault,
    outcome,
  });
  const news = () => {
    const busy = state === "news";
    return {
      charactersMissing: busy,
      textsLost: 0,
      waitingForDisk: false,
      recovered: busy ? 1 : 0,
      vaultFileChanged: false,
      rescuedWaiting: state === "read-only",
      moves: {
        open: busy ? [move("j1", "lock", FORMER, { is: "waiting" })] : [],
        ended: busy ? [move("j2", "lock", HOME, { is: "done", left })] : [],
        damaged: 0,
        stranded: [],
        reappeared: busy ? [{ scope: "general", id: "f5a6b1c2-0000-4000-8000-f5a6b1c2d3e4" }] : [],
        error: null,
      },
    };
  };
  const vault = (id: string, trust: string, notes: number, device: boolean, there = "usable") => ({
    vault: id,
    state: there,
    trust,
    notes,
    device,
  });
  const status = () => {
    const missing = state.startsWith("missing");
    return {
      phase: session === null ? "locked" : "unlocked",
      session,
      open: session === null ? null : state === "read-only" ? FORMER : HOME,
      home: !ready
        ? { is: "none" }
        : missing
          ? { is: "trouble", code: "no-vault" }
          : { is: "ready", vault: HOME },
      vaults: [
        ...(ready && !missing ? [vault(HOME, "home", rows.length, true)] : []),
        ...(state === "unlock-former" || state === "read-only" || state === "news"
          ? [vault(FORMER, "read-only", 7, false)]
          : []),
        ...(state === "elsewhere" && !ready ? [vault(FORMER, "unknown", 0, false)] : []),
      ],
      notes: ready ? rows.length : 0,
      minutes: 5,
      watched: state !== "unwatched",
      settingUp: false,
      news: news(),
    };
  };
  const unlocked = () => {
    session = 1;
    ready = true;
    return { session, vault: HOME, trouble: null, news: news() };
  };
  const refuse = (code: string) => (): never => {
    // The harness's invoke turns it into the bare code, as the backend sends it.
    throw new Error(code);
  };
  const lock = () => {
    session = null;
    send("locked-cover");
    send("locked-changed");
    return null;
  };
  const note = (id: unknown) => {
    const row = rows.find((each) => each.id === id) ?? rows[0];
    if (!row) throw new Error("not-found");
    return {
      session: 1,
      opening: 1,
      id: row.id,
      title: row.title,
      text:
        row.title === "Router at home"
          ? long
            ? `${text}\n\n${"Guests get the second network, the card is in the blue folder.\n".repeat(12)}`
            : text
          : `${String(row.title)}\n\nWhat only I should read.`,
      color: row.color,
      created: row.created,
      updated: row.updated,
      version: VERSION,
      freshness: long && scene.endsWith("-older") ? "older" : row.freshness,
    };
  };
  const nothing = () => null;
  Object.assign(window, { lockedCover: lock });

  return {
    locked_status: status,
    locked_set_names: nothing,
    locked_news_read: nothing,
    locked_set_minutes: (args) => args.minutes,
    locked_enter: nothing,
    locked_leave: nothing,
    locked_lock: lock,
    locked_input: nothing,
    locked_drawn: nothing,
    locked_handed_over: nothing,
    locked_unlock_code: state === "unlock-code" ? refuse("wrong-code") : unlocked,
    locked_unlock_device: unlocked,
    locked_cancel_prompt: nothing,
    locked_begin_set_up: () => ({ code: CODE, asked: [2, 5], vault: HOME }),
    locked_cancel_set_up: nothing,
    locked_copy_code: nothing,
    locked_save_code: () => ({ is: "cancelled" }),
    locked_finish_set_up: unlocked,
    locked_prepare_device: () => ({
      hardware: state === "unconfirmed" ? "unconfirmed" : "confirmed",
    }),
    locked_add_device: nothing,
    locked_cancel_device: nothing,
    locked_list: () => ({
      rows,
      damaged: 0,
      newer: state === "news" ? 1 : 0,
      foreign: 0,
      misplaced: state === "news" ? ["1c2d3e4f-5a6b-4c7d-8e9f-a0b1c2d3e4f5"] : [],
    }),
    locked_search: () => rows.map((row) => row.id),
    locked_open: (args) => note(args.id),
    locked_trash: () => [
      {
        id: "f6a1b2c3-0000-4000-8000-f6a1b2c3d4e5",
        title: "Old door code",
        deletedAt: now - 2 * DAY,
        color: "sand",
        moved: false,
      },
      {
        id: "a6b2c3d4-0000-4000-8000-a6b2c3d4e5f1",
        title: "Holiday surprise",
        deletedAt: now - DAY,
        color: "peach",
        moved: true,
      },
    ],
    locked_versions: () => ({ enabled: true, versions: [] }),
    locked_draft: nothing,
    locked_save: /-waiting(-hover)?$/.test(scene)
      ? () => new Promise(() => undefined)
      : state === "failed" || (long && scene.endsWith("-failed"))
        ? refuse("disk-full")
        : () => ({ is: "saved" }),
    locked_close: nothing,
    locked_discard_blank: () => true,
    locked_copy: nothing,
    locked_sticky_status: () => ({
      phase: session === null ? "locked" : "unlocked",
      session,
      otherVault: state === "sticky-other",
      charactersMissing: false,
    }),
    locked_sticky_unlock: () => new Promise<never>(() => undefined),
    locked_sticky_open: state === "sticky-gone" ? refuse("not-found") : () => note(rows[0]?.id),
    locked_sticky_close: nothing,
  };
}
