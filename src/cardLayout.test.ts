import { describe, expect, it } from "vitest";

import {
  CARD_GAP,
  CARD_WIDTH,
  cellAt,
  columnCount,
  edgeScroll,
  editsFailed,
  editsLoaded,
  editsSaved,
  GRID_ROW,
  gridLanding,
  gridRoom,
  gridStep,
  layoutBoard,
  limited,
  MAX_POSITION,
  MAX_Z,
  movedPlaces,
  moveLimits,
  nearestCard,
  NO_EDITS,
  PEEK,
  shifted,
  viewOfCards,
  viewWith,
  wayTo,
  withEdits,
  type BoardCard,
  type BoardLayout,
  type CardPlace,
  type Direction,
  type Seat,
} from "./cardLayout";

const card = (key: string, height = 100, place: CardPlace | null = null): BoardCard => ({
  key,
  height,
  card: place,
});
const at = (layout: BoardLayout, key: string): Seat => {
  const seat = layout.seats.get(key);
  if (seat === undefined) throw new Error(`${key} missing`);
  return seat;
};
const overlap = (a: Seat, b: Seat) =>
  a.x < b.x + CARD_WIDTH && b.x < a.x + CARD_WIDTH && a.y < b.y + b.height && b.y < a.y + a.height;

/** Three columns wide. */
const WIDE = 3 * CARD_WIDTH + 2 * CARD_GAP;

describe("the columns", () => {
  it("counts the columns that fit, one at least", () => {
    expect(columnCount(WIDE)).toBe(3);
    expect(columnCount(WIDE - 1)).toBe(2);
    expect(columnCount(100)).toBe(1);
  });

  it("puts each card directly below the one above, and no two neighbors on one line", () => {
    const layout = layoutBoard(
      [card("a", 100), card("b", 200), card("c", 60), card("d"), card("e")],
      WIDE,
    );
    expect(["a", "b", "c"].map((key) => at(layout, key).x)).toEqual([0, 290, 580]);
    expect(new Set(["a", "b", "c"].map((key) => at(layout, key).y)).size).toBe(3);
    // The next one goes where there is room first: below the short third card.
    expect(at(layout, "d")).toMatchObject({
      x: 580,
      y: at(layout, "c").y + 60 + CARD_GAP,
      rank: 0,
    });
    expect(at(layout, "e")).toMatchObject({ x: 0, y: 100 + CARD_GAP });
    expect(layout.height).toBe(28 + 200);
  });

  it("fills in around placed cards and never covers one", () => {
    const placed = [
      card("p", 150, { x: 200, y: 40, z: 5 }),
      card("q", 90, { x: 500, y: 300, z: 9 }),
    ];
    const free = Array.from({ length: 12 }, (_, n) => card(`f${String(n)}`, 70 + n * 9));
    const layout = layoutBoard([...free, ...placed], WIDE);
    expect(at(layout, "p")).toMatchObject({ x: 200, y: 40, rank: 1 });
    expect(at(layout, "q")).toMatchObject({ x: 500, y: 300, rank: 2 });
    const seats = [...layout.seats.values()];
    for (const [index, seat] of seats.entries()) {
      for (const other of seats.slice(index + 1)) expect(overlap(seat, other)).toBe(false);
    }
  });
});

describe("placed cards", () => {
  it("draws a card inside a narrower board, and at its own place again in a wide one", () => {
    const cards = [card("p", 100, { x: 900, y: 10, z: 1 })];
    expect(at(layoutBoard(cards, 600), "p").x).toBe(600 - CARD_WIDTH);
    expect(at(layoutBoard(cards, 1400), "p").x).toBe(900);
  });

  it("lets the end of a card look out that another one would hide", () => {
    const layout = layoutBoard(
      [
        card("low", 80, { x: 900, y: 0, z: 1 }),
        card("mid", 90, { x: 1000, y: 0, z: 2 }),
        card("top", 200, { x: 1200, y: 0, z: 3 }),
      ],
      600,
    );
    const end = (key: string) => at(layout, key).y + at(layout, key).height;
    expect(at(layout, "top").y).toBe(0);
    expect(end("mid")).toBe(200 + PEEK);
    expect(end("low")).toBe(200 + 2 * PEEK);
  });

  it("lets a card look out that two others hide only together", () => {
    // Side by side the two cover all of the lowest one, though each leaves half of it free.
    const cards = [
      card("low", 100, { x: 140, y: 40, z: 1 }),
      card("left", 200, { x: 0, y: 0, z: 2 }),
      card("right", 180, { x: CARD_WIDTH, y: 0, z: 3 }),
    ];
    const layout = layoutBoard(cards, WIDE);
    const low = at(layout, "low");
    // Just below the shorter one, no further.
    expect(low.y + low.height).toBe(180 + PEEK);
    expect(at(layout, "left").y).toBe(0);
    // A gap between the two that the mouse can take is enough.
    const apart = layoutBoard(
      cards.map((each) =>
        each.key === "right" ? card("right", 180, { x: CARD_WIDTH + PEEK, y: 0, z: 3 }) : each,
      ),
      WIDE,
    );
    expect(at(apart, "low").y).toBe(40);
  });

  it("leaves a spot of every card free, however the cards are piled up", () => {
    let seed = 7;
    const random = (below: number) => {
      seed = (seed * 16_807) % 2_147_483_647;
      return seed % below;
    };
    for (let round = 0; round < 30; round += 1) {
      const cards = Array.from({ length: 12 }, (_, z) =>
        card(String(z), 60 + random(180), { x: random(400), y: random(200), z }),
      );
      const layout = layoutBoard(cards, 700);
      for (const [index, { key }] of cards.entries()) {
        const seat = at(layout, key);
        const above = cards.slice(index + 1).map((upper) => at(layout, upper.key));
        let free = false;
        for (let x = seat.x; x + PEEK <= seat.x + CARD_WIDTH && !free; x += 1) {
          for (let y = seat.y; y + PEEK <= seat.y + seat.height && !free; y += 1) {
            free = above.every(
              (upper) =>
                upper.x >= x + PEEK ||
                x >= upper.x + CARD_WIDTH ||
                upper.y >= y + PEEK ||
                y >= upper.y + upper.height,
            );
          }
        }
        expect(free, `card ${key} in round ${String(round)}`).toBe(true);
      }
    }
  });

  it("leaves cards alone that overlap only in part", () => {
    const layout = layoutBoard(
      [card("a", 100, { x: 0, y: 0, z: 1 }), card("b", 100, { x: 40, y: 40, z: 2 })],
      WIDE,
    );
    expect(at(layout, "a")).toMatchObject({ x: 0, y: 0 });
  });

  it("keeps every known card where it is while one is dragged", () => {
    const before = layoutBoard([card("a"), card("b"), card("c")], WIDE);
    const during = layoutBoard(
      [card("new"), card("c", 400), card("a", 100, { x: 7, y: 7, z: 1 }), card("b")],
      WIDE,
      before.seats,
    );
    for (const key of ["a", "b", "c"]) expect(at(during, key)).toEqual(at(before, key));
    for (const key of ["a", "b", "c"]) {
      expect(overlap(at(during, "new"), at(before, key))).toBe(false);
    }
  });
});

describe("moving", () => {
  const cards = [
    card("a", 100, { x: 0, y: 0, z: 4 }),
    card("b", 100, { x: 300, y: 50, z: 2 }),
    card("c", 100, { x: 580, y: 500, z: 3 }),
  ];
  const layout = layoutBoard(cards, WIDE);

  it("keeps the cards on the board, together", () => {
    const limits = moveLimits(layout, new Set(["a", "b"]), WIDE, 400);
    expect(limited({ x: -50, y: -50 }, limits)).toEqual({ x: 0, y: 0 });
    // The right one of the two stops both; down they end just below the lowest other card.
    expect(limited({ x: 9999, y: 99_999 }, limits)).toEqual({ x: 280, y: 610 });
  });

  it("goes to the end of the room in sight where nothing lies lower", () => {
    expect(moveLimits(layout, new Set(["c"]), WIDE, 900).maxY).toBe(300);
    expect(moveLimits(layout, new Set(["c"]), WIDE, 100).maxY).toBe(0);
  });

  it("does not move beyond what can be stored, and nothing without cards", () => {
    const low = layoutBoard([card("a", 100, { x: 0, y: MAX_POSITION - 5, z: 1 })], WIDE);
    expect(moveLimits(low, new Set(["a"]), WIDE, 2 * MAX_POSITION).maxY).toBe(5);
    expect(moveLimits(low, new Set(), WIDE, 500)).toEqual({ minX: 0, maxX: 0, minY: 0, maxY: 0 });
  });

  it("lays moved cards on top, in their own order, and touches no other", () => {
    const places = movedPlaces(
      layout,
      cards,
      shifted(layout, new Set(["a", "b"]), { x: 10.4, y: 5 }),
      1_000_000,
    );
    expect(Object.fromEntries(places)).toEqual({
      b: { x: 310, y: 55, z: 1000 },
      a: { x: 10, y: 5, z: 1001 },
    });
  });

  it("goes above a card with a z later than now", () => {
    const later = [card("a"), card("b", 100, { x: 0, y: 0, z: 5000 })];
    const places = movedPlaces(
      layoutBoard(later, WIDE),
      later,
      new Map([["a", { x: 0, y: 0 }]]),
      1000,
    );
    expect(places.get("a")?.z).toBe(5001);
  });

  it("counts the pile again from 0 once the highest z is reached", () => {
    const full = [
      card("a", 100, { x: 0, y: 0, z: 7 }),
      card("b", 100, { x: 300, y: 0, z: MAX_Z }),
      card("c", 100, { x: 580, y: 0, z: MAX_Z - 1 }),
      card("free"),
    ];
    const places = movedPlaces(
      layoutBoard(full, WIDE),
      full,
      new Map([["a", { x: 20, y: 0 }]]),
      Date.now(),
    );
    expect(Object.fromEntries(places)).toEqual({
      c: { x: 580, y: 0, z: 0 },
      b: { x: 300, y: 0, z: 1 },
      a: { x: 20, y: 0, z: 2 },
    });
  });

  it("uses the last free z before it counts again", () => {
    const nearly = [
      card("a", 100, { x: 0, y: 0, z: 1 }),
      card("b", 100, { x: 300, y: 0, z: MAX_Z - 1 }),
    ];
    const move = (keys: string[]) =>
      movedPlaces(
        layoutBoard(nearly, WIDE),
        nearly,
        new Map(keys.map((key) => [key, { x: 0, y: 0 }])),
        0,
      );
    expect(Object.fromEntries(move(["a"]))).toEqual({ a: { x: 0, y: 0, z: MAX_Z } });
    expect([...move(["a", "b"]).values()].every(({ z }) => z <= MAX_Z)).toBe(true);
  });

  it("scrolls only near the edges, faster the nearer", () => {
    expect(edgeScroll(300, 0, 600)).toBe(0);
    expect(edgeScroll(40, 0, 600)).toBeLessThan(0);
    expect(edgeScroll(599, 0, 600)).toBeGreaterThan(edgeScroll(560, 0, 600));
  });
});

describe("the grid", () => {
  const land = (
    cards: readonly BoardCard[],
    keys: readonly string[],
    delta: { x: number; y: number },
    width = WIDE,
  ) => {
    const layout = layoutBoard(cards, width);
    const lead = keys[0] ?? "";
    const { x, y } = at(layout, lead);
    const cell = cellAt({ x: x + delta.x, y: y + delta.y }, width);
    return Object.fromEntries(
      gridLanding(gridRoom(layout, cards, new Set(keys), width), lead, cell) ?? [],
    );
  };

  it("finds the nearest field the board has", () => {
    expect(cellAt({ x: 140, y: 29 }, WIDE)).toEqual({ column: 0, row: 1 });
    expect(cellAt({ x: 150, y: 31 }, WIDE)).toEqual({ column: 1, row: 2 });
    expect(cellAt({ x: 5000, y: -40 }, WIDE)).toEqual({ column: 2, row: 0 });
    expect(cellAt({ x: 5000, y: 0 }, 100)).toEqual({ column: 0, row: 0 });
  });

  it("lays a card into the columns of the cards without a place, in even steps", () => {
    const cards = [card("a", 100, { x: 13, y: 7, z: 1 })];
    expect(land(cards, ["a"], { x: 260, y: 96 })).toEqual({ a: { x: 290, y: 100 } });
  });

  it("takes the nearest free place, below or above, where another placed card lies", () => {
    const cards = [card("a", 100, { x: 0, y: 0, z: 1 }), card("b", 200, { x: 290, y: 200, z: 2 })];
    expect(land(cards, ["a"], { x: 290, y: 330 })).toEqual({ a: { x: 290, y: 420 } });
    expect(land(cards, ["a"], { x: 290, y: 130 })).toEqual({ a: { x: 290, y: 80 } });
    // No room above the uppermost card, so it goes below.
    const top = [card("a", 100, { x: 0, y: 0, z: 1 }), card("b", 200, { x: 290, y: 40, z: 2 })];
    expect(land(top, ["a"], { x: 290, y: 10 })).toEqual({ a: { x: 290, y: 260 } });
  });

  /** Lays `keys` down after `delta` and draws the board anew, as the window does. */
  const drop = (
    cards: readonly BoardCard[],
    keys: readonly string[],
    delta: { x: number; y: number },
    width = WIDE,
  ) => {
    const landing = new Map(Object.entries(land(cards, keys, delta, width)));
    const places = movedPlaces(layoutBoard(cards, width), cards, landing, 1_000_000);
    const after = layoutBoard(
      cards.map((each) => ({ ...each, card: places.get(each.key) ?? each.card })),
      width,
    );
    return { landing, after };
  };
  /** The moved cards lie at their outlines and on no other card with a place. */
  const expectClear = (
    cards: readonly BoardCard[],
    { landing, after }: ReturnType<typeof drop>,
  ) => {
    for (const [key, point] of landing) {
      expect(at(after, key)).toMatchObject(point);
      for (const { key: other, card: place } of cards) {
        if (other === key || place === null) continue;
        expect(overlap(at(after, key), at(after, other)), `${key} on ${other}`).toBe(false);
      }
    }
  };

  it("counts on the card below going back to its own place once the upper one is gone", () => {
    const cards = [
      card("low", 136, { x: 290, y: 300, z: 1 }),
      card("top", 136, { x: 290, y: 300, z: 2 }),
    ];
    expect(at(layoutBoard(cards, WIDE), "low").y).toBe(328);
    for (const y of [-60, -110, -10, 40, 90]) {
      const result = drop(cards, ["top"], { x: 0, y });
      expect(result.landing.size).toBe(1);
      expectClear(cards, result);
    }
  });

  it("covers no placed card after the drop, whatever the arrangement", () => {
    let seed = 7;
    const random = (below: number) => {
      seed = (seed * 16_807) % 2_147_483_647;
      return seed % below;
    };
    for (let round = 0; round < 1500; round += 1) {
      const width = [400, 600, WIDE, 1200][random(4)] ?? WIDE;
      const cards = Array.from({ length: 3 + random(14) }, (_, n) =>
        card(
          `c${String(n)}`,
          50 + random(260),
          random(5) === 0
            ? null
            : { x: random(3) * 145 + random(2) * random(500), y: random(700), z: random(40) },
        ),
      );
      const keys = cards.slice(0, 1 + random(3)).map(({ key }) => key);
      const result = drop(cards, keys, { x: random(900) - 450, y: random(900) - 450 }, width);
      expect(result.landing.size).toBe(keys.length);
      expectClear(cards, result);
    }
  });

  it("finds the free place quickly among thousands of cards", () => {
    // Gaps just too small for the moving cards, in every column and all the way down.
    const lying = Array.from({ length: 2500 }, (_, n) =>
      card(`l${String(n)}`, 60, { x: (n % 3) * 290, y: Math.floor(n / 3) * 118, z: n }),
    );
    const moving = Array.from({ length: 100 }, (_, n) =>
      card(`m${String(n)}`, 40 + (n % 5) * 9, { x: (n % 3) * 290, y: n * 70, z: 5000 + n }),
    );
    const cards = [...moving, ...lying];
    const layout = layoutBoard(cards, WIDE);
    const keys = new Set(moving.map(({ key }) => key));
    const room = gridRoom(layout, cards, keys, WIDE);
    const start = performance.now();
    for (let row = 0; row < 10; row += 1) gridLanding(room, "m0", { column: 0, row });
    expect((performance.now() - start) / 10).toBeLessThan(100);
  });

  it("respects a card that lies freely across two columns", () => {
    const cards = [card("a", 100, { x: 580, y: 0, z: 1 }), card("b", 100, { x: 145, y: 0, z: 2 })];
    expect(land(cards, ["a"], { x: -580, y: 0 })).toEqual({ a: { x: 0, y: 120 } });
    expect(land(cards, ["a"], { x: -290, y: 0 })).toEqual({ a: { x: 290, y: 120 } });
  });

  it("lets cards without a place make way", () => {
    const cards = [card("a", 100, { x: 580, y: 0, z: 1 }), card("f1"), card("f2")];
    const landing = land(cards, ["a"], { x: -580, y: 0 });
    expect(landing).toEqual({ a: { x: 0, y: 0 } });
    const layout = layoutBoard(
      [card("a", 100, { x: 0, y: 0, z: 1 }), card("f1"), card("f2")],
      WIDE,
    );
    expect(overlap(at(layout, "a"), at(layout, "f1"))).toBe(false);
    expect(overlap(at(layout, "a"), at(layout, "f2"))).toBe(false);
  });

  it("moves several cards as one block, held by the board's edges and by cards in the way", () => {
    const cards = [
      card("a", 100, { x: 0, y: 0, z: 1 }),
      card("b", 100, { x: 290, y: 40, z: 2 }),
      card("c", 100, { x: 580, y: 300, z: 3 }),
    ];
    expect(land(cards, ["a", "b"], { x: 290, y: 100 })).toEqual({
      a: { x: 290, y: 100 },
      b: { x: 580, y: 140 },
    });
    // "b" would lie on "c": both go on together.
    expect(land(cards, ["a", "b"], { x: 290, y: 320 })).toEqual({
      a: { x: 290, y: 380 },
      b: { x: 580, y: 420 },
    });
    expect(land(cards, ["b", "a"], { x: 9999, y: -500 })).toEqual({
      a: { x: 290, y: 0 },
      b: { x: 580, y: 40 },
    });
  });

  it("puts cards that covered each other one below the other", () => {
    const cards = [
      card("a", 100, { x: 0, y: 0, z: 1 }),
      card("b", 100, { x: 40, y: 20, z: 2 }),
      card("c", 100, { x: 60, y: 50, z: 3 }),
    ];
    const landing = land(cards, ["b", "a", "c"], { x: 290, y: 0 });
    expect(landing).toEqual({
      a: { x: 290, y: 0 - 0 },
      b: { x: 290, y: 120 },
      c: { x: 290, y: 240 },
    });
  });

  it("never lays a card on a placed one, wherever it is dropped", () => {
    const cards = [
      card("a", 130, { x: 0, y: 900, z: 9 }),
      card("a2", 90, { x: 300, y: 930, z: 8 }),
      ...Array.from({ length: 14 }, (_, n) =>
        card(`p${String(n)}`, 60 + n * 13, { x: (n * 137) % 590, y: (n * 71) % 800, z: n }),
      ),
    ];
    const layout = layoutBoard(cards, WIDE);
    const moving = new Set(["a", "a2"]);
    const room = gridRoom(layout, cards, moving, WIDE);
    for (let x = 0; x < 900; x += 97) {
      for (let y = 0; y < 1000; y += 33) {
        const landing = gridLanding(room, "a", cellAt({ x, y }, WIDE));
        expect(landing?.size).toBe(2);
        for (const [key, point] of landing ?? []) {
          expect(point.x % (CARD_WIDTH + CARD_GAP)).toBe(0);
          expect(point.y % GRID_ROW).toBe(0);
          const seat = { ...at(layout, key), ...point };
          for (const [other, taken] of layout.seats) {
            if (!moving.has(other)) expect(overlap(seat, taken)).toBe(false);
          }
        }
      }
    }
  });

  describe("by keyboard", () => {
    const step = (
      cards: readonly BoardCard[],
      direction: Direction,
      keys: readonly string[] = ["a"],
    ) => {
      const layout = layoutBoard(cards, WIDE);
      const landing = gridStep(
        gridRoom(layout, cards, new Set(keys), WIDE),
        keys[0] ?? "",
        direction,
      );
      return landing === null ? null : Object.fromEntries(landing);
    };

    it("goes one field further, from between two fields to the next one that way", () => {
      const on = [card("a", 100, { x: 290, y: 100, z: 1 })];
      expect(step(on, "right")).toEqual({ a: { x: 580, y: 100 } });
      expect(step(on, "left")).toEqual({ a: { x: 0, y: 100 } });
      expect(step(on, "down")).toEqual({ a: { x: 290, y: 120 } });
      expect(step(on, "up")).toEqual({ a: { x: 290, y: 80 } });
      const off = [card("a", 100, { x: 200, y: 111, z: 1 })];
      expect(step(off, "right")).toEqual({ a: { x: 290, y: 120 } });
      expect(step(off, "left")).toEqual({ a: { x: 0, y: 120 } });
      expect(step(off, "down")).toEqual({ a: { x: 290, y: 120 } });
      expect(step(off, "up")).toEqual({ a: { x: 290, y: 100 } });
    });

    it("stops at the edges and never goes the other way there", () => {
      const corner = [card("a", 100, { x: 0, y: 0, z: 1 })];
      expect(step(corner, "left")).toBeNull();
      expect(step(corner, "up")).toBeNull();
      const beyond = [card("a", 100, { x: 700, y: 0, z: 1 })];
      const wider = layoutBoard(beyond, WIDE + 200);
      const room = gridRoom(wider, beyond, new Set(["a"]), WIDE + 200);
      expect(gridStep(room, "a", "right")).toBeNull();
      // The other card of the block is at the edge already; this one lies between two columns.
      const pair = [card("a", 100, { x: 150, y: 0, z: 1 }), card("b", 100, { x: 0, y: 300, z: 2 })];
      expect(step(pair, "left", ["a", "b"])).toBeNull();
    });

    it("passes the cards in the way, up and down", () => {
      const cards = (y: number) => [
        card("a", 100, { x: 0, y, z: 1 }),
        card("b", 200, { x: 0, y: 120, z: 2 }),
        card("c", 100, { x: 0, y: 340, z: 3 }),
      ];
      expect(step(cards(0), "down")).toEqual({ a: { x: 0, y: 460 } });
      expect(step(cards(460), "up")).toEqual({ a: { x: 0, y: 0 } });
    });

    it("gets from everywhere to the end of the column", () => {
      const others = Array.from({ length: 9 }, (_, n) =>
        card(`p${String(n)}`, 50 + n * 17, { x: (n * 83) % 300, y: 60 + n * 190, z: n + 2 }),
      );
      let y = 0;
      for (let press = 0; press < 200 && y < 2000; press += 1) {
        const next = step([card("a", 100, { x: 0, y, z: 1 }), ...others], "down")?.a;
        expect(next?.y).toBeGreaterThan(y);
        y = next?.y ?? y;
      }
      expect(y).toBeGreaterThanOrEqual(2000);
    });
  });
});

describe("what is in sight", () => {
  const seat = (y: number, height = 100): Seat => ({ x: 0, y, height, rank: 1 });
  const board = (...seats: Seat[]): BoardLayout => ({
    seats: new Map(seats.map((each, index) => [String(index), each])),
    height: 0,
  });

  it("moves the view no further than a card needs", () => {
    const view = { top: 500, height: 400 };
    expect(viewWith(seat(600), view)).toBe(500);
    expect(viewWith(seat(850), view)).toBe(850 + 100 + CARD_GAP - 400);
    expect(viewWith(seat(480), view)).toBe(480 - CARD_GAP);
    expect(viewWith(seat(850, 600), view)).toBe(850 - CARD_GAP);
  });

  it("says which way a card lies that is not in sight", () => {
    const view = { top: 500, height: 400 };
    expect(wayTo({ y: 380, height: 100 }, view)).toBe("up");
    expect(wayTo({ y: 420, height: 100 }, view)).toBe("up");
    expect(wayTo({ y: 430, height: 100 }, view)).toBeNull();
    expect(wayTo({ y: 870, height: 100 }, view)).toBeNull();
    expect(wayTo({ y: 880, height: 100 }, view)).toBe("down");
  });

  it("goes to the uppermost card only while none is in sight", () => {
    const view = { top: 0, height: 700 };
    expect(viewOfCards(board(seat(3000), seat(2400)), view)).toBe(2400 + 100 + CARD_GAP - 700);
    expect(viewOfCards(board(seat(100), seat(2400)), { top: 1000, height: 700 })).toBe(
      100 - CARD_GAP,
    );
    expect(viewOfCards(board(seat(3000), seat(650)), view)).toBeNull();
    // A sliver at the edge is not a card in sight.
    expect(viewOfCards(board(seat(695)), view)).not.toBeNull();
    expect(viewOfCards(board(), view)).toBeNull();
  });
});

describe("the arrow keys", () => {
  const layout = layoutBoard(
    [
      card("a", 100, { x: 0, y: 0, z: 1 }),
      card("b", 100, { x: 300, y: 30, z: 2 }),
      card("c", 100, { x: 20, y: 200, z: 3 }),
      card("d", 100, { x: 330, y: 260, z: 4 }),
    ],
    WIDE,
  );

  it("goes to the nearest card in the direction", () => {
    expect(nearestCard(layout, "a", "right")).toBe("b");
    expect(nearestCard(layout, "a", "down")).toBe("c");
    expect(nearestCard(layout, "d", "up")).toBe("b");
    expect(nearestCard(layout, "d", "left")).toBe("c");
  });

  it("stays where no card lies that way", () => {
    expect(nearestCard(layout, "a", "up")).toBeNull();
    expect(nearestCard(layout, "a", "left")).toBeNull();
    expect(nearestCard(layout, "gone", "down")).toBeNull();
  });

  it("reaches every card from every other", () => {
    const many = layoutBoard(
      [
        ...Array.from({ length: 9 }, (_, n) => card(`f${String(n)}`, 60 + ((n * 37) % 90))),
        ...Array.from({ length: 9 }, (_, n) =>
          card(`p${String(n)}`, 80, { x: (n * 211) % 560, y: (n * 137) % 700, z: n }),
        ),
      ],
      WIDE,
    );
    for (const start of many.seats.keys()) {
      const seen = new Set([start]);
      for (const key of seen) {
        for (const way of ["up", "down", "left", "right"] as const) {
          const next = nearestCard(many, key, way);
          if (next !== null) seen.add(next);
        }
      }
      expect(seen.size).toBe(many.seats.size);
    }
  });
});

describe("places on their way to the disk", () => {
  const there: CardPlace = { x: 1, y: 2, z: 3 };
  const turns = (turn: number) => new Map([["a", turn]]);

  it("shows a place until a load that began after the write is in", () => {
    let edits = withEdits(NO_EDITS, new Map([["a", there]]), 1);
    // Load 4 began before the write was done: it may have read the old place.
    edits = editsLoaded(edits, 3);
    edits = editsSaved(edits, turns(1), 4);
    edits = editsLoaded(edits, 4);
    expect(edits.get("a")?.card).toEqual(there);
    expect(editsLoaded(edits, 5).size).toBe(0);
  });

  it("takes a place back when its write failed, but not a newer one", () => {
    const first = withEdits(NO_EDITS, new Map([["a", there]]), 1);
    expect(editsFailed(first, turns(1)).size).toBe(0);
    const second = withEdits(first, new Map([["a", null]]), 2);
    expect(editsFailed(second, turns(1)).get("a")?.card).toBeNull();
    expect(editsSaved(second, turns(1), 9).get("a")?.settled).toBeNull();
  });
});
