// The free board of the paper look (ADR 0039): where every card lies, how a move ends and which
// card an arrow key reaches. Pure functions; CardBoard.tsx measures the cards and draws the
// result, useCardPlaces.ts keeps and saves the places.

/** A note's own place, as the backend keeps it: px from the board's corner, `z` higher on top. */
export interface CardPlace {
  x: number;
  y: number;
  z: number;
}

export interface Point {
  x: number;
  y: number;
}

/**
 * How cards behave when they are moved (`CardMode` in settings.rs): they cannot be, a moved card comes
 * to rest on the grid, or it lies exactly where it is dropped. Switching moves no card.
 */
export const CARD_MODES = ["fixed", "snap", "free"] as const;
export type CardMode = (typeof CARD_MODES)[number];

/** Every card is this wide, so cards laid side by side stay so in a window of another size. */
export const CARD_WIDTH = 280;
/** Between cards that lie in the columns, the rows' inset (`--row-inset`). */
export const CARD_GAP = 10;
/** Below this width of the room the cards stand in one column and do not move. */
export const FREE_BOARD_MIN = 560;
/** How far one press of Alt and an arrow key moves a card. */
export const KEY_STEP = 20;
/** The grid's even steps down; its columns are those of the cards without a place. */
export const GRID_ROW = 20;
/** The limits of the backend (`CardPlace` in meta.rs). */
export const MAX_POSITION = 100_000;
export const MAX_Z = 4_294_967_295;
/** What stays in sight of a card that lies under another one. */
export const PEEK = 28;
/** A card not measured yet. */
const HEIGHT_GUESS = 120;
/** Where each column begins, so the first cards do not stand on one line either. */
const COLUMN_STARTS: readonly number[] = [0, 28, 12, 36];

export interface BoardCard {
  key: string;
  /** Its measured height; `undefined` before that. */
  height: number | undefined;
  card: CardPlace | null;
}

/** A card as drawn. `rank`: 0 in the columns, from 1 on for the pile of placed cards. */
export interface Seat extends Point {
  height: number;
  rank: number;
}

export interface BoardLayout {
  seats: ReadonlyMap<string, Seat>;
  /** The board's height: to the end of the lowest card. */
  height: number;
}

const clamp = (value: number, low: number, high: number) => Math.max(low, Math.min(value, high));

export function columnCount(width: number): number {
  return Math.max(1, Math.floor((width + CARD_GAP) / (CARD_WIDTH + CARD_GAP)));
}

/** The largest `x` a card of a board this wide can have. */
function lastX(width: number): number {
  return Math.max(0, width - CARD_WIDTH);
}

/**
 * The first `y` from the card's own on where the `above` cards (sorted by `y`) together leave a spot
 * of `PEEK` by `PEEK` px of it in sight, so the mouse can take it. A free spot can always be pushed
 * left until it touches the card's own edge or the right edge of a card above, so only the columns
 * beginning there are looked through, each for its first gap that reaches the card.
 */
function reachableY(lower: Seat, above: readonly Seat[]): number {
  const spot = Math.min(PEEK, lower.height);
  const over = above.filter(
    (seat) => Math.abs(seat.x - lower.x) < CARD_WIDTH && seat.y + seat.height > lower.y,
  );
  const starts = new Set([lower.x]);
  for (const { x } of over) {
    if (x + CARD_WIDTH > lower.x && x + PEEK <= lower.x) starts.add(x + CARD_WIDTH);
  }
  let best = Infinity;
  for (const x of starts) {
    /** Where the free room below the cards passed so far begins. */
    let free = lower.y;
    let y = lower.y;
    for (const seat of over) {
      if (y >= best) break;
      if (seat.x >= x + PEEK || x >= seat.x + CARD_WIDTH) continue;
      if (seat.y - free >= spot) break;
      free = Math.max(free, seat.y + seat.height);
      // With its end looking out into that room.
      y = Math.max(lower.y, free + spot - lower.height);
    }
    best = Math.min(best, y);
    if (best === lower.y) break;
  }
  return best;
}

/**
 * The placed cards, lowest first. Drawn inside the board's width; the stored place stays, so a
 * wider window brings it back. A card the ones above it would hide, alone or together, is drawn a
 * little lower, so its end looks out and the mouse can always reach it.
 */
function placedSeats(cards: readonly BoardCard[], width: number): [string, Seat][] {
  const pile = cards
    .flatMap(({ key, height, card }) => (card === null ? [] : [{ key, height, card }]))
    .sort((a, b) => a.card.z - b.card.z)
    .map(({ key, height, card }, index): [string, Seat] => [
      key,
      {
        x: clamp(card.x, 0, lastX(width)),
        y: Math.max(0, card.y),
        height: height ?? HEIGHT_GUESS,
        rank: index + 1,
      },
    ]);
  // From the top of the pile down: what lies above a card has its final place already.
  const above: Seat[] = [];
  for (const [, seat] of [...pile].reverse()) {
    seat.y = reachableY(seat, above);
    const next = above.findIndex((other) => other.y > seat.y);
    above.splice(next === -1 ? above.length : next, 0, seat);
  }
  return pile;
}

/** The first `y` from `from` on where a card fits between the `taken` seats. */
function firstFree(x: number, from: number, height: number, taken: readonly Seat[]): number {
  let y = from;
  for (;;) {
    const top = y;
    const blocker = taken.find(
      (seat) =>
        seat.x < x + CARD_WIDTH + CARD_GAP &&
        x < seat.x + CARD_WIDTH + CARD_GAP &&
        seat.y < top + height + CARD_GAP &&
        top < seat.y + seat.height + CARD_GAP,
    );
    if (blocker === undefined) return y;
    // Always further down, so this ends.
    y = blocker.y + blocker.height + CARD_GAP;
  }
}

/**
 * Where every card lies on a board of this width. Cards with a place of their own come first; the
 * others fill the free room in columns, in the list's order, each directly below the one above.
 * `held`: while a card is dragged, every card known then stays exactly where it was drawn, so
 * nothing jumps when the list loads again meanwhile.
 */
export function layoutBoard(
  cards: readonly BoardCard[],
  width: number,
  held: ReadonlyMap<string, Seat> | null = null,
): BoardLayout {
  const seats = new Map<string, Seat>();
  for (const { key } of cards) {
    const seat = held?.get(key);
    if (seat !== undefined) seats.set(key, seat);
  }
  const open = cards.filter(({ key }) => !seats.has(key));
  for (const [key, seat] of placedSeats(open, width)) seats.set(key, seat);

  const taken = [...seats.values()];
  const columns = Array.from({ length: columnCount(width) }, (_, index) => {
    const start = COLUMN_STARTS[index % COLUMN_STARTS.length] ?? 0;
    return { x: index * (CARD_WIDTH + CARD_GAP), start, next: start };
  });
  for (const { key, height = HEIGHT_GUESS } of open) {
    if (seats.has(key)) continue;
    let best: { column: (typeof columns)[number]; y: number } | null = null;
    for (const column of columns) {
      const y = firstFree(column.x, column.next, height, taken);
      // Measured from the column's own start, so the first cards run from left to right.
      if (best === null || y - column.start < best.y - best.column.start) best = { column, y };
    }
    if (best === null) continue;
    seats.set(key, { x: best.column.x, y: best.y, height, rank: 0 });
    best.column.next = best.y + height + CARD_GAP;
  }

  let bottom = 0;
  for (const seat of seats.values()) bottom = Math.max(bottom, seat.y + seat.height);
  return { seats, height: bottom };
}

// ---- Moving ------------------------------------------------------------------------------------

export interface MoveLimits {
  minX: number;
  maxX: number;
  minY: number;
  maxY: number;
}

/**
 * How far cards can move together: inside the board's width, and down to the end of the room in
 * sight (`viewBottom`) or just below the lowest other card, whichever is lower.
 */
export function moveLimits(
  layout: BoardLayout,
  moving: ReadonlySet<string>,
  width: number,
  viewBottom: number,
): MoveLimits {
  let left = Infinity;
  let right = -Infinity;
  let top = Infinity;
  let bottom = -Infinity;
  let lowest = 0;
  let others = 0;
  for (const [key, seat] of layout.seats) {
    if (!moving.has(key)) {
      others = Math.max(others, seat.y + seat.height);
      continue;
    }
    left = Math.min(left, seat.x);
    right = Math.max(right, seat.x);
    top = Math.min(top, seat.y);
    lowest = Math.max(lowest, seat.y);
    bottom = Math.max(bottom, seat.y + seat.height);
  }
  if (left === Infinity) return { minX: 0, maxX: 0, minY: 0, maxY: 0 };
  const height = bottom - top;
  const maxTop = Math.max(viewBottom - height, others + CARD_GAP, top);
  return {
    minX: 0 - left,
    maxX: Math.max(0, lastX(width) - right),
    minY: 0 - top,
    maxY: Math.max(0, Math.min(maxTop - top, MAX_POSITION - lowest)),
  };
}

export function limited(delta: Point, limits: MoveLimits): Point {
  return {
    x: clamp(delta.x, limits.minX, limits.maxX),
    y: clamp(delta.y, limits.minY, limits.maxY),
  };
}

// ---- The grid ------------------------------------------------------------------------------------

/** From one column of the grid to the next. */
const GRID_COLUMN = CARD_WIDTH + CARD_GAP;

/** A field of the grid, counted from the board's corner. */
export interface GridCell {
  column: number;
  row: number;
}

/** The field nearest to a point; the column is one the board has. */
export function cellAt(point: Point, width: number): GridCell {
  return {
    column: clamp(Math.round(point.x / GRID_COLUMN), 0, columnCount(width) - 1),
    row: Math.max(0, Math.round(point.y / GRID_ROW)),
  };
}

/** The rows a card of this height needs until the next one can begin below it. */
function rowsOf(height: number): number {
  return Math.ceil((height + CARD_GAP) / GRID_ROW);
}

interface GridCard extends GridCell {
  key: string;
  height: number;
}

/**
 * The moving cards on the grid, each on the field nearest to where it is drawn. Cards that covered
 * each other there stand one below the other, so none hides another once they are laid down.
 */
function gridCards(
  layout: BoardLayout,
  moving: ReadonlySet<string>,
  width: number,
): readonly GridCard[] {
  /** The first free row of each column. */
  const next = new Map<number, number>();
  return [...layout.seats]
    .filter(([key]) => moving.has(key))
    .sort(([, a], [, b]) => a.y - b.y || a.x - b.x)
    .map(([key, seat]) => {
      const cell = cellAt(seat, width);
      const row = Math.max(cell.row, next.get(cell.column) ?? 0);
      next.set(cell.column, row + rowsOf(seat.height));
      return { key, height: seat.height, column: cell.column, row };
    });
}

/** What a move over the grid needs to know; reckoned once, when the cards are taken up. */
export interface GridRoom {
  seats: ReadonlyMap<string, Seat>;
  block: readonly GridCard[];
  width: number;
  /** The cards with a place of their own that reach into each column. */
  columns: readonly (readonly Seat[])[];
}

/**
 * The grid for `moving`. The other cards count where they are drawn once these are gone: a card
 * that only looks out from below a moving one goes back to its own place then.
 */
export function gridRoom(
  layout: BoardLayout,
  cards: readonly BoardCard[],
  moving: ReadonlySet<string>,
  width: number,
): GridRoom {
  const lying = placedSeats(
    cards.filter(({ key }) => !moving.has(key)),
    width,
  ).map(([, seat]) => seat);
  return {
    seats: layout.seats,
    block: gridCards(layout, moving, width),
    width,
    columns: Array.from({ length: columnCount(width) }, (_, column) =>
      lying.filter((seat) => Math.abs(seat.x - column * GRID_COLUMN) < GRID_COLUMN),
    ),
  };
}

/**
 * For the block `aside` columns further, whether a card is in its way with its uppermost card on
 * row 0, 1, 2 and so on; every row after the last one is free. Each pair of a moving and a lying
 * card bars one run of rows. Only the ends of the runs are noted and then added up, so the work
 * grows with the pairs and the rows, not with their product.
 */
function barredRows(room: GridRoom, aside: number, highest: number): readonly boolean[] {
  /** At each row how many runs begin, less how many ended right before it. */
  const turns: number[] = [];
  for (const card of room.block) {
    const below = card.row - highest;
    for (const seat of room.columns[card.column + aside] ?? []) {
      const first = Math.floor((seat.y - CARD_GAP - card.height) / GRID_ROW) + 1 - below;
      const end = Math.ceil((seat.y + seat.height + CARD_GAP) / GRID_ROW) - below;
      if (end <= 0) continue;
      while (turns.length <= end) turns.push(0);
      const from = Math.max(0, first);
      turns[from] = (turns[from] ?? 0) + 1;
      turns[end] = (turns[end] ?? 0) - 1;
    }
  }
  let runs = 0;
  return turns.map((turn) => {
    runs += turn;
    return runs > 0;
  });
}

/**
 * Where the moving cards come to rest on the grid when the card `lead` goes to the field `cell`.
 * They move as one block, so they keep their arrangement. Where one of them would lie on a card
 * with a place of its own, the block takes the nearest free place in its columns, or, with `way`,
 * the next one that way; cards without a place make way by themselves (`layoutBoard`). `null`: there
 * is none.
 */
export function gridLanding(
  room: GridRoom,
  lead: string,
  cell: GridCell,
  way: 1 | -1 | null = null,
): ReadonlyMap<string, Point> | null {
  const { block } = room;
  const first = block.find(({ key }) => key === lead);
  if (first === undefined) return null;
  const columns = block.map(({ column }) => column);
  const aside = clamp(
    cell.column - first.column,
    0 - Math.min(...columns),
    room.columns.length - 1 - Math.max(...columns),
  );
  const highest = Math.min(...block.map(({ row }) => row));
  const wish = highest + cell.row - first.row;
  if (way === -1 && wish < 0) return null;
  // The upper edge holds the whole block back, not only the card under the pointer.
  const start = Math.max(0, wish);
  const barred = barredRows(room, aside, highest);
  let down = start;
  while (barred[down] === true) down += 1;
  let up = start;
  while (barred[up] === true) up -= 1;
  if (way === -1 && up < 0) return null;
  const nearerUp = up >= 0 && start - up < down - start;
  const top = way === -1 || (way === null && nearerUp) ? up : down;
  return new Map(
    block.map(({ key, column, row }) => [
      key,
      { x: (column + aside) * GRID_COLUMN, y: (row - highest + top) * GRID_ROW },
    ]),
  );
}

/**
 * Where a press of Alt and an arrow key takes the cards on the grid: one field further, past the
 * cards in the way. `null` where nothing lies that way but the edge.
 */
export function gridStep(
  room: GridRoom,
  lead: string,
  direction: Direction,
): ReadonlyMap<string, Point> | null {
  const seat = room.seats.get(lead);
  if (seat === undefined) return null;
  const { x: dx, y: dy } = DIRECTIONS[direction];
  // From between two fields the next one that way, also when the other is nearer.
  const next = (value: number, step: number, sign: number) =>
    sign > 0 ? Math.floor(value / step) + 1 : Math.ceil(value / step) - 1;
  const cell = cellAt(seat, room.width);
  if (dx !== 0) cell.column = next(seat.x, GRID_COLUMN, dx);
  else cell.row = next(seat.y, GRID_ROW, dy);
  const way = dy > 0 ? 1 : dy < 0 ? -1 : null;
  const landing = gridLanding(room, lead, cell, way);
  const at = landing?.get(lead);
  // At the edge a card off the grid would otherwise go back a little.
  if (at === undefined || (at.x - seat.x) * dx + (at.y - seat.y) * dy <= 0) return null;
  return landing;
}

/** Where `moving` lies after all of it moved by `delta`. */
export function shifted(
  layout: BoardLayout,
  moving: ReadonlySet<string>,
  delta: Point,
): ReadonlyMap<string, Point> {
  return new Map(
    [...layout.seats].flatMap(([key, { x, y }]) =>
      moving.has(key) ? [[key, { x: x + delta.x, y: y + delta.y }] as const] : [],
    ),
  );
}

/**
 * The places to save for cards laid down at `landing`: they lie on top of the pile and keep their
 * order among themselves. The first gets a `z` above every other card and of at least the time in
 * seconds, so it also lies above cards moved earlier in another view. Where the backend's limit
 * leaves no room for that (a `meta.json` changed by hand), the whole pile is counted again from 0,
 * so the other placed cards come along with a new `z`.
 */
export function movedPlaces(
  layout: BoardLayout,
  cards: readonly Pick<BoardCard, "key" | "card">[],
  landing: ReadonlyMap<string, Point>,
  nowMs: number,
): Map<string, CardPlace> {
  const places = new Map<string, CardPlace>();
  const others = cards
    .flatMap(({ key, card }) => (card === null || landing.has(key) ? [] : [{ key, card }]))
    .sort((a, b) => a.card.z - b.card.z);
  const highest = others.at(-1)?.card.z ?? -1;
  let z = Math.max(highest + 1, Math.floor(nowMs / 1000));
  if (z + landing.size - 1 > MAX_Z) {
    z = 0;
    for (const { key, card } of others) {
      places.set(key, { ...card, z });
      z += 1;
    }
  }
  const rank = (key: string) => layout.seats.get(key)?.rank ?? 0;
  const pile = [...landing].sort(([a], [b]) => rank(a) - rank(b));
  for (const [key, { x, y }] of pile) {
    places.set(key, {
      x: clamp(Math.round(x), 0, MAX_POSITION),
      y: clamp(Math.round(y), 0, MAX_POSITION),
      z,
    });
    z += 1;
  }
  return places;
}

/** How fast the board scrolls while a card is held near its upper or lower edge, px per frame. */
export function edgeScroll(y: number, top: number, bottom: number): number {
  const zone = 48;
  const fastest = 14;
  if (y < top + zone) return -Math.ceil((Math.min(zone, top + zone - y) / zone) * fastest);
  if (y > bottom - zone) return Math.ceil((Math.min(zone, y - bottom + zone) / zone) * fastest);
  return 0;
}

// ---- What is in sight ----------------------------------------------------------------------------

/** The part of the board the room shows: from `top` on, in the board's own px. */
export interface View {
  top: number;
  height: number;
}

/** Where the view begins once the whole card is in it, moved no further than needed. */
export function viewWith(seat: Seat, view: View): number {
  const first = seat.y - CARD_GAP;
  const last = seat.y + seat.height + CARD_GAP - view.height;
  // A card taller than the room shows its beginning.
  return Math.min(first, Math.max(view.top, last));
}

/** The way to a card of which not even `PEEK` px are in sight; `null` while it can be seen. */
export function wayTo(seat: Pick<Seat, "y" | "height">, view: View): "up" | "down" | null {
  const spot = Math.min(PEEK, seat.height);
  if (seat.y + seat.height - view.top < spot) return "up";
  return view.top + view.height - seat.y < spot ? "down" : null;
}

/**
 * Where the view must begin after other cards came in, so the board never looks empty: at the
 * uppermost card while none is in sight, else `null`.
 */
export function viewOfCards(layout: BoardLayout, view: View): number | null {
  let first: Seat | null = null;
  for (const seat of layout.seats.values()) {
    if (wayTo(seat, view) === null) return null;
    if (first === null || seat.y < first.y) first = seat;
  }
  return first === null ? null : viewWith(first, view);
}

// ---- The arrow keys ----------------------------------------------------------------------------

export type Direction = "up" | "down" | "left" | "right";

/** One step in a direction, as a unit vector. */
export const DIRECTIONS: Readonly<Record<Direction, Point>> = {
  up: { x: 0, y: -1 },
  down: { x: 0, y: 1 },
  left: { x: -1, y: 0 },
  right: { x: 1, y: 0 },
};

/** The nearest card in a direction from `from`, or `null` if none lies there. */
export function nearestCard(
  layout: BoardLayout,
  from: string,
  direction: Direction,
): string | null {
  const start = layout.seats.get(from);
  if (start === undefined) return null;
  const { x: dx, y: dy } = DIRECTIONS[direction];
  const upright = dx === 0;
  const keys = [...layout.seats.keys()];
  const origin = keys.indexOf(from);
  let best: { key: string; cost: number } | null = null;
  for (const [index, key] of keys.entries()) {
    const seat = layout.seats.get(key);
    if (seat === undefined || key === from) continue;
    const across = Math.abs(
      upright ? seat.x - start.x : seat.y + seat.height / 2 - start.y - start.height / 2,
    );
    let along = upright
      ? (seat.y + seat.height / 2 - start.y - start.height / 2) * dy
      : (seat.x - start.x) * dx;
    // Two cards on the very same spot: the list's order says which one comes next.
    if (along === 0 && across === 0) along = (index - origin) * (dx + dy) > 0 ? 0.001 : -1;
    if (along <= 0) continue;
    const reach = upright ? CARD_WIDTH : (seat.height + start.height) / 2;
    const beside = across < reach;
    // Neither beside it nor within a wide cone: it lies in another direction.
    if (!beside && along * 2 < across) continue;
    const cost = along + (beside ? across * 0.5 : across * 2);
    if (best === null || cost < best.cost) best = { key, cost };
  }
  return best?.key ?? null;
}

// ---- Places on their way to the disk -----------------------------------------------------------

/**
 * A place shown before the backend has it. `turn` tells a newer move of the same card apart;
 * `settled` is the last load of the list begun before the write was done: only a later one surely
 * read the new place, so until then this one is shown and nothing jumps back.
 */
export interface CardEdit {
  card: CardPlace | null;
  turn: number;
  settled: number | null;
}

export type CardEdits = ReadonlyMap<string, CardEdit>;

export const NO_EDITS: CardEdits = new Map();

export function withEdits(
  edits: CardEdits,
  places: ReadonlyMap<string, CardPlace | null>,
  turn: number,
): CardEdits {
  const next = new Map(edits);
  for (const [key, card] of places) next.set(key, { card, turn, settled: null });
  return next;
}

/** The write of these turns ended after load number `load` began. */
export function editsSaved(edits: CardEdits, turns: ReadonlyMap<string, number>, load: number) {
  const next = new Map(edits);
  for (const [key, edit] of edits) {
    if (turns.get(key) === edit.turn) next.set(key, { ...edit, settled: load });
  }
  return next;
}

/** The write failed: those cards go back, unless they were moved again since. */
export function editsFailed(edits: CardEdits, turns: ReadonlyMap<string, number>): CardEdits {
  return new Map([...edits].filter(([key, edit]) => turns.get(key) !== edit.turn));
}

/** Load number `load` is in the list: what it surely read is no longer needed here. */
export function editsLoaded(edits: CardEdits, load: number): CardEdits {
  const kept = [...edits].filter(([, edit]) => edit.settled === null || edit.settled >= load);
  return kept.length === edits.size ? edits : new Map(kept);
}
