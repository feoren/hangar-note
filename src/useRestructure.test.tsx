// @vitest-environment happy-dom
import { act, useEffect } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Notice } from "./NoticeSlot";
import { createTranslator } from "./i18n";
import type { RestructureEnv, SplitEditor } from "./useRestructure";

const api = vi.hoisted(() => ({
  splitNote: vi.fn(),
  mergeNotes: vi.fn(),
  undoRestructure: vi.fn(),
}));
vi.mock("./api", async (load) => ({ ...(await load<object>()), ...api }));

const { useRestructure } = await import("./useRestructure");

const calls: string[] = [];
const said: Notice[] = [];
const dismissed: Notice[] = [];
let root: Root;
let parent: HTMLDivElement;
let hook: ReturnType<typeof useRestructure>;
let saved = true;

const editor: SplitEditor = {
  text: () => "## Trip\npack",
  selectionRange: () => ({ from: 10, to: 10 }),
};

const env: RestructureEnv = {
  t: createTranslator("en"),
  language: "en",
  writable: () => true,
  pane: () => 0,
  hold: (on) => {
    calls.push(on ? "lock" : "unlock");
  },
  editor: () => editor,
  open: () => ({ folder: { path: null }, id: "a" }),
  flush: () => {
    calls.push("flush");
    return Promise.resolve(saved);
  },
  version: () => "v1",
  reload: () => {
    calls.push("reload");
    return Promise.resolve();
  },
  openNote: () => Promise.resolve(),
  inform: (notice) => said.push(notice),
  report: (notice) => said.push(notice),
  dismiss: (notice) => dismissed.push(notice),
  fail: () => undefined,
  place: () => "General",
};

function Probe() {
  const now = useRestructure(env);
  useEffect(() => {
    hook = now;
  });
  return <>{now.dialog}</>;
}

async function settle(run: () => void) {
  await act(async () => {
    run();
    for (let i = 0; i < 30; i++) await Promise.resolve();
  });
}

beforeEach(async () => {
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  calls.length = 0;
  said.length = 0;
  dismissed.length = 0;
  saved = true;
  api.splitNote.mockReset().mockImplementation(() => {
    calls.push("split");
    return Promise.resolve({ id: "b", title: "Trip", undo: 7 });
  });
  api.mergeNotes.mockReset().mockResolvedValue({
    path: null,
    id: "m",
    title: "Both",
    trashed: 1,
    kept: 1,
    skipped: 0,
    undo: 8,
  });
  api.undoRestructure.mockReset().mockResolvedValue(0);
  parent = document.createElement("div");
  document.body.append(parent);
  root = createRoot(parent);
  await settle(() => {
    root.render(<Probe />);
  });
});

afterEach(async () => {
  await settle(() => {
    root.unmount();
  });
  parent.remove();
});

const row = (id: string, onDesktop = false) => ({
  folder: { path: null },
  id,
  title: id,
  onDesktop,
});

describe("moving a part into its own note", () => {
  it("saves first, holds the note still and hands over the whole text", async () => {
    await settle(() => {
      hook.split();
    });
    expect(calls).toEqual(["lock", "flush", "split", "reload", "unlock"]);
    expect(api.splitNote).toHaveBeenCalledWith(
      expect.objectContaining({ expected: "v1", before: "", moved: "## Trip\npack", after: "" }),
    );
    expect(said[0]?.action?.label).toBe("Undo");
  });

  it("writes nothing while the note cannot be saved", async () => {
    saved = false;
    await settle(() => {
      hook.split();
    });
    expect(api.splitNote).not.toHaveBeenCalled();
    expect(calls).toEqual(["lock", "flush", "unlock"]);
  });

  it("says that nothing was taken back once a note was written since", async () => {
    await settle(() => {
      hook.split();
    });
    api.undoRestructure.mockRejectedValue("changed");
    await settle(() => {
      said[0]?.action?.run();
    });
    expect(said.at(-1)?.message).toContain("Not undone");
  });
});

describe("merging", () => {
  it("asks first, then saves the open notes and says what stayed", async () => {
    await settle(() => {
      hook.askMerge([row("one"), row("two")]);
    });
    expect(api.mergeNotes).not.toHaveBeenCalled();
    const items = [...parent.querySelectorAll("li")].map((item) => item.textContent);
    expect(items).toEqual(["one", "two"]);
    await settle(() => {
      parent.querySelector<HTMLButtonElement>("button[type=submit]")?.click();
    });
    expect(calls).toEqual(["lock", "flush", "reload", "unlock"]);
    expect(api.mergeNotes).toHaveBeenCalledWith(
      [
        { folder: { path: null }, id: "one" },
        { folder: { path: null }, id: "two" },
      ],
      "one",
      "Note",
    );
    expect(said[0]?.detail).toContain("1 stayed");
  });

  it("merges nothing while a note cannot be saved, and reads them again after a refusal", async () => {
    const merge = async () => {
      await settle(() => {
        hook.askMerge([row("one"), row("two")]);
      });
      await settle(() => {
        parent.querySelector<HTMLButtonElement>("button[type=submit]")?.click();
      });
    };
    saved = false;
    await merge();
    expect(api.mergeNotes).not.toHaveBeenCalled();
    expect(calls.splice(0)).toEqual(["lock", "flush", "unlock"]);
    saved = true;
    api.mergeNotes.mockRejectedValue("busy");
    await merge();
    expect(calls).toEqual(["lock", "flush", "reload", "unlock"]);
    expect(said.every((notice) => notice.action === undefined)).toBe(true);
  });

  it("is refused for a note on the desktop and needs two notes", async () => {
    await settle(() => {
      hook.askMerge([row("one")]);
      hook.askMerge([row("one"), row("two", true)]);
    });
    expect(parent.querySelector("dialog")).toBeNull();
    expect(said).toHaveLength(1);
  });
});

describe("Undo", () => {
  const undo = async () => {
    await settle(() => {
      hook.split();
    });
    const offered = said.at(-1);
    await settle(() => {
      offered?.action?.run();
    });
    return offered;
  };

  it("is offered again after it failed", async () => {
    api.undoRestructure.mockRejectedValue("busy");
    const offered = await undo();
    expect(dismissed).toEqual([]);
    // Beside the error, which has a place of its own.
    expect(said.filter((each) => each === offered)).toHaveLength(2);
  });

  it("is offered again while the note cannot be saved", async () => {
    await settle(() => {
      hook.split();
    });
    const offered = said.at(-1);
    saved = false;
    await settle(() => {
      offered?.action?.run();
    });
    expect(dismissed).toEqual([]);
    expect(said.at(-1)).toBe(offered);
  });

  it("goes once it is done or the notes moved on", async () => {
    expect(await undo()).toBe(dismissed[0]);
    api.undoRestructure.mockRejectedValue("changed");
    expect(await undo()).toBe(dismissed[1]);
  });
});

describe("merging more notes than one action takes", () => {
  it("says so instead of asking for a name", async () => {
    await settle(() => {
      hook.askMerge(Array.from({ length: 101 }, (_, at) => row(String(at))));
    });
    expect(parent.querySelector("dialog")).toBeNull();
    expect(said[0]?.message).toContain("100");
  });
});

describe("what stayed after a merge", () => {
  it("is counted in words that fit one note", async () => {
    await settle(() => {
      hook.askMerge([row("one"), row("two")]);
    });
    await settle(() => {
      parent.querySelector<HTMLButtonElement>("button[type=submit]")?.click();
    });
    expect(said[0]?.detail).toBe("1 stayed because it changed meanwhile.");
  });
});
