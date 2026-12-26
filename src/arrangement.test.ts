import { describe, expect, it } from "vitest";

import {
  arranged,
  besideTarget,
  closed,
  focusedOn,
  focusStepped,
  largeToggled,
  ONE_NOTE,
  PANE_COUNT,
  paneToOpen,
  placed,
  zoneOf,
  type Arrangement,
} from "./arrangement";
import { dice } from "./testDice";
import { LAYOUT_IDS, zoneCount } from "./snapLayouts";

const holds =
  (...panes: number[]) =>
  (pane: number) =>
    panes.includes(pane);

const of = (
  layout: Arrangement["layout"],
  slots: number[],
  focus = slots[0] ?? 0,
  large = false,
): Arrangement => ({ layout, slots, focus, large });

describe("another layout", () => {
  it("keeps the notes in their order and adds empty panes", () => {
    const { next, closing } = arranged(of("pair", [2, 0], 0), "quad", holds(2, 0));
    expect(next).toEqual(of("quad", [2, 0, 1, 3], 0));
    expect(closing).toEqual([]);
  });

  it("closes what has no room and never the focused note", () => {
    const { next, closing } = arranged(of("quad", [0, 1, 2, 3], 3), "pair", holds(0, 1, 2, 3));
    expect(next).toEqual(of("pair", [0, 3], 3));
    expect(closing).toEqual([1, 2]);
  });

  it("drops empty panes before notes", () => {
    const { next, closing } = arranged(of("quad", [0, 1, 2, 3], 0), "pair", holds(1, 3));
    expect(next).toEqual(of("pair", [1, 3], 1));
    expect(closing).toEqual([]);
  });

  it("with as many zones moves nothing", () => {
    expect(arranged(of("pair", [1, 0], 0), "rows", holds(0, 1)).next).toEqual(
      of("rows", [1, 0], 0),
    );
  });
});

describe("placing a note", () => {
  it("swaps two notes in the same layout", () => {
    const step = placed(of("pair", [0, 1], 0), "pair", 1, 0, holds(0, 1));
    expect(step.next).toEqual(of("pair", [1, 0], 0));
    expect(step.closing).toEqual([]);
  });

  it("gives a note not open yet the pane of its zone", () => {
    expect(placed(of("pair", [0, 1], 0), "pair", 1, null, holds(0, 1)).next).toEqual(
      of("pair", [0, 1], 1),
    );
  });

  it("splits: the notes shown keep their order around the new one", () => {
    expect(placed(ONE_NOTE, "pair", 0, null, holds(0)).next.slots).toEqual([1, 0]);
    expect(placed(ONE_NOTE, "rows", 1, null, holds(0)).next.slots).toEqual([0, 1]);
    const two = of("pair", [0, 1], 0);
    expect(placed(two, "triple", 1, null, holds(0, 1)).next).toEqual(of("triple", [0, 2, 1], 2));
    expect(placed(two, "mainStack", 2, null, holds(0, 1)).next.slots).toEqual([0, 1, 2]);
  });

  it("in a smaller layout keeps the focused note beside it", () => {
    const step = placed(of("quad", [0, 1, 2, 3], 2), "pair", 0, null, holds(0, 1, 2, 3));
    expect(step.next.slots[1]).toBe(2);
    expect(step.next.focus).toBe(step.next.slots[0]);
    expect(step.next.slots[0]).not.toBe(2);
  });

  it("shows an open note alone and closes the others", () => {
    const step = placed(of("triple", [0, 1, 2], 0), "single", 0, 2, holds(0, 1, 2));
    expect(step.next).toEqual(of("single", [2], 2));
    expect(step.closing).toEqual([0, 1]);
  });
});

describe("closing a pane", () => {
  it("gives its room to the others", () => {
    expect(closed(of("quad", [0, 1, 2, 3], 1), 1, holds(0, 1, 2, 3))).toEqual({
      next: of("mainStack", [0, 2, 3], 2),
      closing: [1],
    });
    expect(closed(of("pair", [0, 1], 0), 1, holds(0, 1)).next).toEqual(of("single", [0], 0));
    expect(closed(of("rows", [3, 1], 1), 1, holds(3)).closing).toEqual([]);
  });

  it("the last one loses only its note", () => {
    expect(closed(ONE_NOTE, 0, holds(0))).toEqual({ next: ONE_NOTE, closing: [0] });
  });

  it("leaves an unknown pane alone", () => {
    expect(closed(ONE_NOTE, 3, holds(0, 3))).toEqual({ next: ONE_NOTE, closing: [] });
  });
});

describe("the focus and the large note", () => {
  it("steps around in reading order", () => {
    const three = of("triple", [2, 0, 1], 2);
    expect(focusStepped(three, 1).focus).toBe(0);
    expect(focusStepped(three, -1).focus).toBe(1);
    expect(focusStepped(ONE_NOTE, 1)).toBe(ONE_NOTE);
  });

  it("ignores a pane that is not shown", () => {
    expect(focusedOn(ONE_NOTE, 2)).toBe(ONE_NOTE);
  });

  it("makes a note large and small again", () => {
    const two = of("pair", [0, 1], 0);
    const large = largeToggled(two, 1);
    expect(large).toEqual(of("pair", [0, 1], 1, true));
    expect(largeToggled(large)).toEqual(of("pair", [0, 1], 1));
    expect(largeToggled(ONE_NOTE)).toBe(ONE_NOTE);
  });
});

describe("where a note opens", () => {
  it("takes an empty pane before the focused note's", () => {
    const three = of("triple", [0, 1, 2], 1);
    expect(paneToOpen(three, holds(0, 1, 2), false)).toBe(1);
    expect(paneToOpen(three, holds(0, 1), false)).toBe(2);
    expect(paneToOpen(three, holds(0), false)).toBe(1);
  });

  it("never opens a note out of sight", () => {
    expect(paneToOpen(of("pair", [0, 1], 0, true), holds(0), false)).toBe(0);
    expect(paneToOpen(of("pair", [0, 1], 0), holds(0), true)).toBe(0);
  });

  it("beside: the next larger layout, at four the last other pane", () => {
    expect(besideTarget(ONE_NOTE, holds(0))).toEqual({ layout: "pair", zone: 1 });
    expect(besideTarget(of("pair", [0, 1]), holds(0, 1))).toEqual({ layout: "mainStack", zone: 2 });
    expect(besideTarget(of("triple", [0, 1, 2]), holds(0, 2))).toEqual({
      layout: "triple",
      zone: 1,
    });
    expect(besideTarget(of("quad", [0, 1, 2, 3], 3), () => true)).toEqual({
      layout: "quad",
      zone: 2,
    });
  });
});

describe("any sequence of steps", () => {
  it("keeps every zone its own pane, the focus in sight and no note out of the arrangement", () => {
    for (let seed = 1; seed <= 300; seed += 1) {
      const roll = dice(seed);
      let now = ONE_NOTE;
      const notes = new Set<number>();
      const filled = (pane: number) => notes.has(pane);
      for (let turn = 0; turn < 40; turn += 1) {
        const layout = LAYOUT_IDS[roll(LAYOUT_IDS.length)] ?? "single";
        const open = now.slots[roll(now.slots.length)] ?? 0;
        const before = new Set(notes);
        let kept = -1;
        switch (roll(6)) {
          case 0: {
            const step = arranged(now, layout, filled);
            if (filled(now.focus)) kept = now.focus;
            step.closing.forEach((pane) => notes.delete(pane));
            now = step.next;
            break;
          }
          case 1: {
            const step = placed(now, layout, roll(zoneCount(layout)), open, filled);
            kept = filled(open) ? open : -1;
            step.closing.forEach((pane) => notes.delete(pane));
            now = step.next;
            expect(now.focus).toBe(open);
            break;
          }
          case 2: {
            const zone = roll(zoneCount(layout));
            const step = placed(now, layout, zone, null, filled);
            step.closing.forEach((pane) => notes.delete(pane));
            now = step.next;
            expect(zoneOf(now, now.focus)).toBe(zone);
            notes.add(now.focus);
            break;
          }
          case 3: {
            const step = closed(now, open, filled);
            step.closing.forEach((pane) => notes.delete(pane));
            now = step.next;
            break;
          }
          case 4:
            notes.add(paneToOpen(now, filled, roll(2) === 0));
            break;
          default:
            now = roll(2) === 0 ? largeToggled(now, open) : focusStepped(now, 1);
        }
        const where = `seed ${String(seed)}, turn ${String(turn)}`;
        expect(now.slots, where).toHaveLength(zoneCount(now.layout));
        expect(new Set(now.slots).size, where).toBe(now.slots.length);
        expect(
          now.slots.every((pane) => pane >= 0 && pane < PANE_COUNT),
          where,
        ).toBe(true);
        expect(now.slots, where).toContain(now.focus);
        // A note nobody sees would keep unsaved text out of sight.
        for (const pane of notes) expect(now.slots, where).toContain(pane);
        if (kept >= 0 && before.has(kept)) expect(notes.has(kept), where).toBe(true);
      }
    }
  });
});
