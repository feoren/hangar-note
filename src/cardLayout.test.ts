import { describe, expect, it } from "vitest";

import {
  CARD_GAP,
  CARD_WIDTH,
  columnCount,
  edgeScroll,
  editsFailed,
  editsLoaded,
  editsSaved,
  layoutBoard,
  limited,
  MAX_POSITION,
  MAX_Z,
  movedPlaces,
  moveLimits,
  nearestCard,
  NO_EDITS,
  PEEK,
  viewOfCards,
  viewWith,
  withEdits,
  type BoardCard,
  type BoardLayout,
  type CardPlace,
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
    const places = movedPlaces(layout, cards, new Set(["a", "b"]), { x: 10.4, y: 5 }, 1_000_000);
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
      new Set(["a"]),
      { x: 0, y: 0 },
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
      new Set(["a"]),
      { x: 20, y: 0 },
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
      movedPlaces(layoutBoard(nearly, WIDE), nearly, new Set(keys), { x: 0, y: 0 }, 0);
    expect(Object.fromEntries(move(["a"]))).toEqual({ a: { x: 0, y: 0, z: MAX_Z } });
    expect([...move(["a", "b"]).values()].every(({ z }) => z <= MAX_Z)).toBe(true);
  });

  it("scrolls only near the edges, faster the nearer", () => {
    expect(edgeScroll(300, 0, 600)).toBe(0);
    expect(edgeScroll(40, 0, 600)).toBeLessThan(0);
    expect(edgeScroll(599, 0, 600)).toBeGreaterThan(edgeScroll(560, 0, 600));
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
