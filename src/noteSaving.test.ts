import { describe, expect, it } from "vitest";

import { dice } from "./testDice";
import { createNoteSaving, type SaveJob, type SaveOutcome } from "./noteSaving";
import { noteKey } from "./notes";

const EMPTY: { id: string | null; text: string } = { id: null, text: "" };
const GENERAL = { path: null };
const keyOf = (id: string) => noteKey({ folder: GENERAL, id });

/** A disk that knows versions, refuses a stale write and fails on demand. */
function disk(notes: Record<string, string>) {
  const files = new Map(Object.entries(notes).map(([id, text]) => [id, { text, version: 1 }]));
  const gates: (() => void)[] = [];
  const state = { failing: false, gates, held: false };
  return {
    state,
    text: (id: string) => files.get(id)?.text,
    version: (id: string) => String(files.get(id)?.version ?? 0),
    outside: (id: string, text: string) => {
      files.set(id, { text, version: (files.get(id)?.version ?? 0) + 1 });
    },
    read: async (id: string) => {
      await Promise.resolve();
      if (state.failing) throw new Error("unreadable");
      const file = files.get(id);
      return file === undefined ? null : { text: file.text, version: String(file.version) };
    },
    write: async (job: SaveJob): Promise<string> => {
      if (state.held) await new Promise<void>((go) => state.gates.push(go));
      else await Promise.resolve();
      if (state.failing) throw new Error("disk full");
      const file = files.get(job.id);
      if (file === undefined || String(file.version) !== job.base) throw new Error("changed");
      files.set(job.id, { text: job.text, version: file.version + 1 });
      return String(file.version + 1);
    },
  };
}

function saver(at: ReturnType<typeof disk>, appended: (job: SaveJob) => void = () => undefined) {
  const outcomes: SaveOutcome["kind"][] = [];
  const saving = createNoteSaving(() => ({
    write: at.write,
    tooLarge: (text) => text.length > 100,
    isChanged: (error) => error instanceof Error && error.message === "changed",
    read: (ref) => at.read(ref.id),
    appended,
    done: (outcome) => outcomes.push(outcome.kind),
  }));
  return { saving, outcomes };
}

describe("one note's text on its way to its file", () => {
  it("is busy only while text is on its way, not for a save with nothing to do", async () => {
    const at = disk({ a: "" });
    const { saving } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    const nothing = saving.flush();
    expect(saving.busy()).toBe(false);
    expect(await nothing).toBe(true);
    at.state.held = true;
    saving.typed(GENERAL, "a", "one");
    const save = saving.flush();
    await Promise.resolve();
    expect(saving.waits()).toBe(false);
    expect(saving.busy()).toBe(true);
    at.state.gates.forEach((go) => {
      go();
    });
    expect(await save).toBe(true);
    expect(saving.busy()).toBe(false);
  });

  it("waits for nothing once a text refused for a change outside was written after all", async () => {
    const answers = [Promise.reject(new Error("changed")), Promise.resolve("3")];
    const saving = createNoteSaving(() => ({
      write: () => answers.shift() ?? Promise.resolve("2"),
      tooLarge: () => false,
      isChanged: () => true,
      read: () => Promise.resolve(null),
      appended: () => undefined,
      done: () => undefined,
    }));
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    saving.typed(GENERAL, "a", "one");
    const save = saving.flush();
    await Promise.resolve();
    // The note was left while its text was on the way.
    saving.opened({ folder: GENERAL, id: "b" }, "1");
    saving.typed(GENERAL, "b", "two");
    expect(await save).toBe(false);
    expect(await saving.flush()).toBe(true);
    expect(saving.waits()).toBe(false);
  });

  it("saves against the version it was read with, then against its own", async () => {
    const at = disk({ a: "" });
    const { saving, outcomes } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    saving.typed(GENERAL, "a", "one");
    expect(saving.waits()).toBe(true);
    expect(await saving.flush()).toBe(true);
    saving.typed(GENERAL, "a", "two");
    expect(await saving.flush()).toBe(true);
    expect(at.text("a")).toBe("two");
    expect(saving.versionOf(keyOf("a"))).toBe("3");
    expect(outcomes).toEqual(["saved", "saved"]);
  });

  it("sends text typed during a save on the version that save brings back", async () => {
    const at = disk({ a: "" });
    const { saving } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    saving.typed(GENERAL, "a", "one");
    at.state.held = true;
    const first = saving.flush();
    await Promise.resolve();
    saving.typed(GENERAL, "a", "one two");
    at.state.held = false;
    at.state.gates.forEach((go) => {
      go();
    });
    expect(await first).toBe(true);
    expect(saving.waiting()).toBe(true);
    expect(await saving.flush()).toBe(true);
    expect(at.text("a")).toBe("one two");
  });

  it("keeps a text that could not be saved, and saves it once it can", async () => {
    const at = disk({ a: "" });
    const { saving, outcomes } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    saving.typed(GENERAL, "a", "kept");
    at.state.failing = true;
    expect(await saving.flush()).toBe(false);
    expect(saving.waiting()).toBe(true);
    at.state.failing = false;
    expect(await saving.flush()).toBe(true);
    expect(at.text("a")).toBe("kept");
    expect(outcomes).toEqual(["failed", "saved"]);
  });

  it("never writes over a change from outside, and says so once", async () => {
    const at = disk({ a: "" });
    const { saving, outcomes } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    at.outside("a", "from outside");
    saving.typed(GENERAL, "a", "mine");
    expect(await saving.flush()).toBe(false);
    expect(await saving.flush()).toBe(false);
    expect(outcomes).toEqual(["changed"]);
    expect(at.text("a")).toBe("from outside");
    expect(saving.conflicted()).toBe(true);
    saving.drop();
    expect(saving.waits()).toBe(false);
    expect(await saving.flush()).toBe(true);
  });

  it("keeps a text over the limit", async () => {
    const at = disk({ a: "" });
    const { saving, outcomes } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    saving.typed(GENERAL, "a", "x".repeat(101));
    expect(await saving.flush()).toBe(false);
    expect(saving.waiting()).toBe(true);
    expect(outcomes).toEqual(["tooLarge"]);
  });

  it("keeps text of a note just left beside what is typed in the next one", async () => {
    const at = disk({ a: "", b: "" });
    const { saving } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1");
    saving.typed(GENERAL, "a", "late words");
    // Shown without waiting for the save, which the notes area never does.
    saving.opened({ folder: GENERAL, id: "b" }, "1");
    saving.typed(GENERAL, "b", "next");
    at.state.failing = true;
    expect(await saving.flush()).toBe(false);
    expect(saving.waits()).toBe(true);
    at.state.failing = false;
    expect(await saving.flush()).toBe(true);
    expect(at.text("a")).toBe("late words");
    expect(at.text("b")).toBe("next");
    expect(saving.waits()).toBe(false);
  });

  it("sends text of a note it does not know against no version, so it is refused", async () => {
    const at = disk({ a: "there" });
    const { saving } = saver(at);
    saving.typed(GENERAL, "a", "blind");
    expect(await saving.flush()).toBe(false);
    expect(at.text("a")).toBe("there");
  });
});

describe("text appended to the file outside (the inbox, ADR 0068)", () => {
  it("is kept below what was typed, on the version it brought", async () => {
    const at = disk({ a: "old" });
    const shown: string[] = [];
    const { saving, outcomes } = saver(at, (job) => shown.push(job.text));
    saving.opened({ folder: GENERAL, id: "a" }, "1", "old");
    at.outside("a", "old\n\nfrom the inbox");
    saving.typed(GENERAL, "a", "old and typed");
    expect(await saving.flush()).toBe(true);
    expect(at.text("a")).toBe("old and typed\n\nfrom the inbox");
    expect(shown).toEqual(["old and typed\n\nfrom the inbox"]);
    expect(outcomes).toEqual(["saved"]);
    expect(saving.waits()).toBe(false);
    expect(saving.versionOf(keyOf("a"))).toBe(at.version("a"));
  });

  it("is kept with the text of a note just left, never in the next one", async () => {
    const at = disk({ a: "old", b: "" });
    const { saving } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1", "old");
    saving.typed(GENERAL, "a", "old and typed");
    at.outside("a", "old\n\nfrom the inbox");
    saving.opened({ folder: GENERAL, id: "b" }, "1", "");
    saving.typed(GENERAL, "b", "next");
    expect(await saving.flush()).toBe(true);
    expect(at.text("a")).toBe("old and typed\n\nfrom the inbox");
    expect(at.text("b")).toBe("next");
  });

  it("takes no other change outside for an append", async () => {
    const at = disk({ a: "old" });
    const { saving, outcomes } = saver(at);
    saving.opened({ folder: GENERAL, id: "a" }, "1", "old");
    at.outside("a", "another text");
    saving.typed(GENERAL, "a", "old and typed");
    expect(await saving.flush()).toBe(false);
    expect(outcomes).toEqual(["changed"]);
    expect(at.text("a")).toBe("another text");
  });
});

describe("four notes side by side, any sequence of steps", () => {
  it("never loses typed text and never writes it into another note", async () => {
    for (let seed = 1; seed <= 120; seed += 1) {
      const roll = dice(seed);
      const ids = ["a", "b", "c", "d", "e", "f"];
      const at = disk(Object.fromEntries(ids.map((id) => [id, `${id}:`])));
      const panes = [0, 1, 2, 3].map(() => {
        const pane = { ...EMPTY };
        const made = saver(at, (job) => {
          if (pane.id === job.id) pane.text = job.text;
        });
        return Object.assign(pane, made);
      });
      let count = 0;
      const read = (pane: (typeof panes)[number], id: string) => {
        pane.id = id;
        pane.text = at.text(id) ?? "";
        pane.saving.opened({ folder: GENERAL, id }, at.version(id), pane.text);
        pane.saving.settle();
      };
      for (let turn = 0; turn < 60; turn += 1) {
        const pane = panes[roll(4)];
        const id = ids[roll(ids.length)];
        if (pane === undefined || id === undefined) continue;
        switch (roll(7)) {
          case 0:
          case 1:
            if (pane.id === null) break;
            count += 1;
            pane.text += `${pane.id}${String(count)} `;
            pane.saving.typed(GENERAL, pane.id, pane.text);
            break;
          case 2:
            // Opening another note leaves this one: only once it is saved.
            if (panes.some((other) => other.id === id)) break;
            if (!(await pane.saving.flush())) break;
            read(pane, id);
            break;
          case 3:
            at.outside(id, `${at.text(id) ?? ""}${id}! `);
            break;
          case 5:
            at.outside(id, `${(at.text(id) ?? "").trimEnd()}\n\n${id}+${String(turn)}\n`);
            break;
          case 4:
            at.state.failing = !at.state.failing;
            break;
          default:
            // Not awaited: saves of several notes overlap.
            void pane.saving.flush();
        }
        for (const each of ids) {
          const words = (at.text(each) ?? "").replace(`${each}:`, "").split(/\s+/).filter(Boolean);
          expect(
            words.every((word) => word.startsWith(each)),
            `seed ${String(seed)}: ${each} holds "${words.join(" ")}"`,
          ).toBe(true);
        }
      }
      at.state.failing = false;
      for (const pane of panes) {
        const saved = await pane.saving.flush();
        // On disk, or refused because of a change outside and still here.
        if (pane.id === null) continue;
        if (saved && !pane.saving.waits()) {
          const known = pane.saving.versionOf(keyOf(pane.id));
          if (known === at.version(pane.id)) expect(at.text(pane.id)).toBe(pane.text);
        } else {
          expect(pane.saving.conflicted()).toBe(true);
          expect(pane.saving.waiting()).toBe(true);
        }
      }
    }
  });
});
