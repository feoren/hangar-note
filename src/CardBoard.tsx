// The free board of the paper look (ADR 0039): the cards lie where they were dropped, the others
// in columns around them (cardLayout.ts). This component measures the room and the cards, places
// them and moves them: by mouse through the one drag gesture of the notes area (`BoardHandle`, see
// `startRowDrag` in useNotesArea.tsx), by keyboard with Alt and the arrow keys. In a narrow room
// the cards stand in one plain column.
//
// The list's order stays the order in the document, for Tab and for screen readers.

import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type CSSProperties,
  type KeyboardEvent,
} from "react";

import {
  CARD_GAP,
  DIRECTIONS,
  edgeScroll,
  FREE_BOARD_MIN,
  KEY_STEP,
  layoutBoard,
  limited,
  MAX_POSITION,
  movedPlaces,
  moveLimits,
  nearestCard,
  viewOfCards,
  viewWith,
  type BoardCard,
  type BoardLayout,
  type CardPlace,
  type Direction,
  type Point,
  type Seat,
  type View,
} from "./cardLayout";
import { noteKey } from "./notes";
import { matchMoveShortcut } from "./shortcuts";
import type { NotesModel, Row } from "./useNotesArea";

/** A drag of one or more cards, from the moment it is one. */
export interface BoardDrag {
  /** The pointer moved; whether it is over the board. */
  move: (at: Point) => boolean;
  /** Lays the cards down where they are. */
  drop: () => void;
  /** The cards go back. */
  cancel: () => void;
}

/** What the board offers the notes area's drag gesture. */
export interface BoardHandle {
  grab: (row: Row, start: Point) => BoardDrag | null;
}

/** How a card is drawn and reached on the board. */
export interface CardSeat {
  className: string;
  style: CSSProperties;
  attach: (element: HTMLElement | null) => void;
  /** The nearest card in a direction, for the arrow keys; `null` in one column. */
  nearest: ((direction: Direction) => string | null) | null;
  /** `true` when the key moved the card. */
  onMoveKey: (event: KeyboardEvent<HTMLElement>) => boolean;
}

interface Measured {
  narrow: boolean;
  width: number;
  heights: ReadonlyMap<string, number>;
}

/** The cards of a running drag, and every card's seat when it began. */
interface Held {
  seats: ReadonlyMap<string, Seat>;
  moving: ReadonlySet<string>;
}

const UNMEASURED: Measured = { narrow: true, width: 0, heights: new Map() };
/** Above every card of the pile while it is dragged. */
const DRAG_Z = 100_000;

function sameHeights(a: ReadonlyMap<string, number>, b: ReadonlyMap<string, number>): boolean {
  return a.size === b.size && [...a].every(([key, height]) => b.get(key) === height);
}

const px = (value: number) => `${String(value)}px`;

/** What the room around the board shows of it, and how to show another part. */
function boardView(list: HTMLElement | null): { view: View; show: (top: number) => void } | null {
  const room = list?.closest<HTMLElement>(".paper-board");
  if (!list || !room) return null;
  // The list's messages can stand above the board.
  const above = list.getBoundingClientRect().top - room.getBoundingClientRect().top;
  return {
    view: { top: 0 - above, height: room.clientHeight },
    show: (top) => {
      room.scrollTop += top + above;
    },
  };
}

/** What a card on the board gets. */
export interface CardProps {
  m: NotesModel;
  row: Row;
  index: number;
  seat: CardSeat;
}

export function CardBoard({ m, card: Card }: { m: NotesModel; card: ComponentType<CardProps> }) {
  const { t, visible, cards, registerBoard } = m;
  const board = useRef<HTMLUListElement>(null);
  const elements = useRef(new Map<string, HTMLElement>());
  const observer = useRef<ResizeObserver | null>(null);
  const [measured, setMeasured] = useState<Measured>(UNMEASURED);
  const [held, setHeld] = useState<Held | null>(null);
  /** Told to screen readers after a step by keyboard. */
  const [told, setTold] = useState("");
  const { narrow, width } = measured;

  const measure = useRef(() => {
    const list = board.current;
    const room = list?.closest<HTMLElement>(".paper-board");
    if (!list || !room) return;
    const next: Measured = {
      // Without the scroll bar, so its coming and going never switches between the two.
      narrow: room.offsetWidth < FREE_BOARD_MIN,
      width: list.clientWidth,
      heights: new Map([...elements.current].map(([key, card]) => [key, card.offsetHeight])),
    };
    setMeasured((now) =>
      now.narrow === next.narrow &&
      now.width === next.width &&
      sameHeights(now.heights, next.heights)
        ? now
        : next,
    );
  });

  // Before the paint whenever other cards show, or the cards change their width.
  const boardCards: BoardCard[] = visible.map((row) => {
    const key = noteKey(row);
    return { key, height: measured.heights.get(key), card: row.card };
  });
  const shownKeys = boardCards.map(({ key }) => key).join("\n\n");
  useLayoutEffect(() => {
    measure.current();
  }, [shownKeys, narrow]);

  useLayoutEffect(() => {
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(() => {
      measure.current();
    });
    observer.current = watch;
    const room = board.current?.closest(".paper-board");
    if (room) watch.observe(room);
    for (const card of elements.current.values()) watch.observe(card);
    return () => {
      watch.disconnect();
      observer.current = null;
    };
  }, []);

  const layout: BoardLayout | null = narrow
    ? null
    : layoutBoard(boardCards, width, held?.seats ?? null);

  // Another search, filter or area: at least one card is in sight, wherever the cards lie. Once per
  // view, as soon as its cards are measured; the same view loaded again scrolls nothing.
  const { shownView } = m;
  const settledView = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (settledView.current === shownView || layout === null || held !== null) return;
    if (boardCards.length === 0 || boardCards.some(({ height }) => height === undefined)) return;
    settledView.current = shownView;
    const shown = boardView(board.current);
    const top = shown === null ? null : viewOfCards(layout, shown.view);
    if (top !== null) shown?.show(top);
  });

  /** The cards that move with `row`: the whole selection when it is one of several chosen. */
  const travellers = (row: Row): Set<string> =>
    new Set(
      (m.selection.count >= 2 && m.selection.isSelected(row) ? m.selection.rows : [row]).map(
        noteKey,
      ),
    );

  /** Lays `moving` down `delta` away from where `from` drew them; their new places come back. */
  const lay = (
    from: BoardLayout,
    moving: ReadonlySet<string>,
    delta: Point,
    soon: boolean,
  ): ReadonlyMap<string, CardPlace> => {
    const places = movedPlaces(from, boardCards, moving, delta, Date.now());
    cards.place(
      visible.flatMap((row) => {
        const card = places.get(noteKey(row));
        return card === undefined ? [] : [{ folder: row.folder, id: row.id, card }];
      }),
      soon,
    );
    return places;
  };

  const latest = useRef({ layout, width, travellers, lay, glide: cards.glide });
  useEffect(() => {
    latest.current = { layout, width, travellers, lay, glide: cards.glide };
  });

  // ---- The drag --------------------------------------------------------------------------------

  /** Ends the drag's listeners; set while one runs. */
  const stopDrag = useRef<(() => void) | null>(null);

  const grab = useRef((row: Row, start: Point): BoardDrag | null => {
    const list = board.current;
    const room = list?.closest<HTMLElement>(".paper-board");
    const from = latest.current.layout;
    if (!list || !room || from === null || !from.seats.has(noteKey(row))) return null;
    const moving = latest.current.travellers(row);
    const listTop = list.getBoundingClientRect().top - room.getBoundingClientRect().top;
    const viewBottom = room.clientHeight - listTop - CARD_GAP;
    const limits = moveLimits(from, moving, latest.current.width, viewBottom);
    const scrolled = room.scrollTop;
    let at = start;
    let delta: Point = { x: 0, y: 0 };
    let frame: number | null = null;

    // The cards follow through two variables, so a move of the pointer renders nothing.
    const follow = () => {
      delta = limited({ x: at.x - start.x, y: at.y - start.y + room.scrollTop - scrolled }, limits);
      list.style.setProperty("--drag-x", px(delta.x));
      list.style.setProperty("--drag-y", px(delta.y));
    };
    const over = () => {
      const box = room.getBoundingClientRect();
      return at.x >= box.left && at.x <= box.right && at.y >= box.top && at.y <= box.bottom;
    };
    const scroll = () => {
      frame = null;
      const box = room.getBoundingClientRect();
      const step = over() ? edgeScroll(at.y, box.top, box.bottom) : 0;
      // Down only as far as the cards themselves can go.
      if (step === 0 || (step > 0 && delta.y >= limits.maxY)) return;
      const before = room.scrollTop;
      room.scrollTop += step;
      if (room.scrollTop === before) return;
      follow();
      frame = requestAnimationFrame(scroll);
    };
    const stop = () => {
      if (frame !== null) cancelAnimationFrame(frame);
      room.removeEventListener("scroll", follow);
      list.style.removeProperty("--drag-x");
      list.style.removeProperty("--drag-y");
      stopDrag.current = null;
      setHeld(null);
    };
    room.addEventListener("scroll", follow);
    stopDrag.current = stop;
    setHeld({ seats: from.seats, moving });

    return {
      move: (next) => {
        at = next;
        follow();
        frame ??= requestAnimationFrame(scroll);
        return over();
      },
      drop: () => {
        if (stopDrag.current !== stop) return;
        stop();
        if (delta.x !== 0 || delta.y !== 0) latest.current.lay(from, moving, delta, false);
      },
      cancel: () => {
        if (stopDrag.current !== stop) return;
        stop();
        latest.current.glide();
      },
    };
  });

  useEffect(
    () => () => {
      stopDrag.current?.();
    },
    [],
  );

  const setFree = cards.setFree;
  useEffect(() => {
    setFree(!narrow);
    registerBoard(narrow ? null : { grab: grab.current });
    return () => {
      setFree(false);
      registerBoard(null);
    };
  }, [narrow, registerBoard, setFree]);

  // ---- The keyboard ----------------------------------------------------------------------------

  /**
   * The card moved by a key, brought into sight. Reckoned from its new seat: on the screen the card
   * still glides there and would be measured where it was.
   */
  const reveal = useRef<string | null>(null);
  useEffect(() => {
    if (reveal.current === null) return;
    const seat = layout?.seats.get(reveal.current);
    const shown = boardView(board.current);
    reveal.current = null;
    if (seat !== undefined && shown !== null) shown.show(viewWith(seat, shown.view));
  });

  const onMoveKey = (row: Row, event: KeyboardEvent<HTMLElement>): boolean => {
    const direction = matchMoveShortcut(event);
    if (direction === null) return false;
    // Also where nothing moves: Alt+Left would leave the page.
    event.preventDefault();
    if (layout === null || held !== null) return true;
    const moving = travellers(row);
    const step = DIRECTIONS[direction];
    // By keyboard a card may go below everything: the board grows and the page follows.
    const limits = moveLimits(layout, moving, width, MAX_POSITION);
    const delta = limited({ x: step.x * KEY_STEP, y: step.y * KEY_STEP }, limits);
    if (delta.x === 0 && delta.y === 0) return true;
    const key = noteKey(row);
    const place = lay(layout, moving, delta, true).get(key);
    reveal.current = key;
    if (place) setTold(t("cards.position", { x: place.x, y: place.y }));
    return true;
  };

  const seatOf = (key: string, row: Row): CardSeat => {
    const seat = layout?.seats.get(key);
    const moves = held?.moving.has(key) === true;
    return {
      className: moves ? "dragging" : "",
      style:
        seat === undefined
          ? {}
          : {
              zIndex: moves ? DRAG_Z + seat.rank : seat.rank,
              translate: moves
                ? `calc(${px(seat.x)} + var(--drag-x, 0px)) calc(${px(seat.y)} + var(--drag-y, 0px))`
                : `${px(seat.x)} ${px(seat.y)}`,
            },
      attach: (element) => {
        const old = elements.current.get(key);
        if (old === element) return;
        if (old !== undefined) observer.current?.unobserve(old);
        if (element === null) {
          elements.current.delete(key);
          return;
        }
        elements.current.set(key, element);
        observer.current?.observe(element);
      },
      nearest: layout === null ? null : (direction) => nearestCard(layout, key, direction),
      onMoveKey: (event) => onMoveKey(row, event),
    };
  };

  const boardClass = [
    "paper-grid",
    layout === null ? "" : "free",
    cards.gliding && held === null ? "gliding" : "",
  ]
    .filter((name) => name !== "")
    .join(" ");
  return (
    <>
      <ul
        ref={board}
        className={boardClass}
        style={layout === null ? undefined : { height: px(layout.height) }}
      >
        {visible.map((row, index) => {
          const key = noteKey(row);
          return <Card key={key} m={m} row={row} index={index} seat={seatOf(key, row)} />;
        })}
      </ul>
      <span className="sr-only" role="status">
        {told}
      </span>
    </>
  );
}
