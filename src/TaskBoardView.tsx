// The task board over a note's tasks (ADR 0077): three columns, cards dragged with the pointer or
// carried with Space, arrows and Enter as on the calendar. Everything shown is read from the text;
// every change is handed back as the whole new text.

import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type RefObject,
} from "react";

import { dropOf, IDLE, pickUp, pointerAt, press, type CalendarMove } from "./calendarMove";
import { localIso, type EditorDue } from "./dueDates";
import type { Translate } from "./i18n";
import {
  endsComposition,
  matchCarryKey,
  matchHistoryKey,
  matchPickUpKey,
  type Platform,
} from "./shortcuts";
import {
  addCard,
  cardsOf,
  COLUMNS,
  editCard,
  moveCard,
  tickSubtask,
  type Card,
  type Column,
} from "./taskBoard";

/** The words typed on the board that are not in the text yet, for whoever is about to leave it. */
export interface TypedCards {
  waiting: () => boolean;
  /** Writes them into `text`, as the note is now; `false`: they could not be and stay here. */
  take: (text: string) => boolean;
  /** Lets them go: the person left without the text that cannot be saved. */
  drop: () => void;
}

export interface TaskBoardProps {
  t: Translate;
  platform: Platform;
  text: string;
  writable: boolean;
  due: EditorDue["format"];
  /** Writes `next` in place of `text`, one step of the history; `false` when the note moved on. */
  onChange: (text: string, next: string) => boolean;
  /** A repeating task got its next turn on `date`. */
  onRepeated: (date: string) => void;
  onHistory: (step: "undo" | "redo") => void;
  onClose: () => void;
  /** Filled while the board is shown. */
  typedRef?: RefObject<TypedCards | null>;
  /** `false` beside a note in use (ADR 0071): then the board never takes the focus by itself. */
  active?: boolean;
}

/**
 * What is being typed: a card's words, or a new card of a column. `base` is the text it was begun
 * on; `value` outlives the field, which a change from outside may move.
 */
type Typing = { base: string; value: string } & (
  { kind: "edit"; line: number; raw: string; column: Column } | { kind: "add"; column: Column }
);

/** Where the typed words belong once the text is another one: their card, if it can be told. */
function rebased(typing: Typing, text: string): Typing {
  if (typing.base === text) return typing;
  const { value, column } = typing;
  if (typing.kind === "edit") {
    const alike = (of: string) => cardsOf(of).filter((card) => card.raw === typing.raw);
    const [card, ...others] = alike(text);
    // One of two alike before: the one left may be the other.
    if (card !== undefined && others.length === 0 && alike(typing.base).length === 1) {
      return { ...typing, base: text, line: card.line };
    }
  }
  // Their card is gone or one of two: the words stay, as a new card.
  return { kind: "add", column, base: text, value };
}

export function TaskBoard(props: TaskBoardProps) {
  const { t, text, writable, onChange, onRepeated, typedRef, active = true } = props;
  const [move, setMoveState] = useState<CalendarMove<number>>(IDLE);
  const moveRef = useRef(move);
  const setMove = useCallback((next: CalendarMove<number>) => {
    moveRef.current = next;
    setMoveState(next);
  }, []);
  const [typing, setTypingState] = useState<Typing | null>(null);
  /** The same ahead of the render, so words taken once are not taken again. */
  const typingRef = useRef(typing);
  const setTyping = useCallback((next: Typing | null) => {
    typingRef.current = next;
    setTypingState(next);
  }, []);
  const [said, setSaid] = useState("");
  const board = useRef<HTMLDivElement>(null);
  const focusLine = useRef<number | null>(null);
  const focusAdd = useRef<Column | null>(null);
  /** The text a card was picked up on: line numbers mean nothing in another one. */
  const heldText = useRef(text);
  const dragged = useRef(false);
  const hintId = useId();
  const cards = cardsOf(text);
  const name = (column: Column) => t(`board.${column}`);

  useLayoutEffect(() => {
    const column = focusAdd.current;
    if (column !== null) {
      const add = `[data-column="${column}"] .board-add`;
      const button = board.current?.querySelector<HTMLElement>(add);
      if (button) {
        focusAdd.current = null;
        button.focus();
      }
    }
    const line = focusLine.current;
    if (line === null) return;
    const card = board.current?.querySelector<HTMLElement>(`[data-line="${String(line)}"]`);
    if (card) {
      focusLine.current = null;
      card.focus();
    }
  });

  // The focus starts on the board, so its keys work from the first press.
  const takesFocus = useRef(active);
  useEffect(() => {
    if (takesFocus.current) board.current?.focus({ preventScroll: true });
  }, []);

  const write = (next: string) => next !== text && onChange(text, next);

  const drop = (state: CalendarMove<number>) => {
    const dropped = dropOf(state);
    setMove(IDLE);
    if (dropped === null) return;
    const column = COLUMNS.find((each) => each === dropped.day);
    const base = heldText.current;
    const card = cardsOf(base).find((each) => each.line === dropped.item);
    if (column === undefined || card === undefined) return;
    const moved = moveCard(base, dropped.item, column, localIso(new Date()));
    focusLine.current = dropped.item;
    // Refused, and said so, when the note is another one by now.
    if (moved.text === base || !onChange(base, moved.text)) return;
    setSaid(t("board.moved", { title: card.title, column: name(column) }));
    if (moved.next !== null) onRepeated(moved.next);
  };
  const dropRef = useRef(drop);
  useEffect(() => {
    dropRef.current = drop;
  });

  const holding = move.kind !== "idle";
  useEffect(() => {
    if (!holding) return;
    const columnAt = (x: number, y: number) => {
      const found = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-column]");
      return found && board.current?.contains(found) ? (found.dataset["column"] ?? null) : null;
    };
    const onPointerMove = (event: PointerEvent) => {
      const now = moveRef.current;
      if (now.kind !== "pressed" && now.kind !== "dragging") return;
      const { clientX: x, clientY: y } = event;
      const next = pointerAt(now, x, y, columnAt(x, y));
      if (next !== now) setMove(next);
    };
    const onPointerUp = () => {
      const now = moveRef.current;
      if (now.kind === "dragging") dragged.current = true;
      if (now.kind === "pressed" || now.kind === "dragging") dropRef.current(now);
    };
    const cancel = () => {
      if (moveRef.current.kind === "dragging") dragged.current = true;
      setMove(IDLE);
    };
    const onPointerDown = () => {
      if (moveRef.current.kind === "carrying") setMove(IDLE);
    };
    const onKey = (event: KeyboardEvent) => {
      const now = moveRef.current;
      const key = matchCarryKey(event);
      if (key === null) return;
      // The focus went into another pane: its keys are not the carried card's.
      const pane = document.activeElement?.closest(".note-pane") ?? null;
      if (now.kind === "carrying" && pane !== null && !pane.contains(board.current)) {
        cancel();
        return;
      }
      if (key.kind === "leave") {
        cancel();
        return;
      }
      if (key.kind !== "cancel" && now.kind !== "carrying") return;
      event.preventDefault();
      event.stopPropagation();
      if (key.kind === "cancel") cancel();
      else if (key.kind === "drop") {
        // A key still held down from the pick up drops nothing.
        if (!event.repeat) dropRef.current(now);
      } else if (now.kind === "carrying") {
        // Left and up are the column before, right and down the one after.
        const at = COLUMNS.findIndex((each) => each === now.target) + Math.sign(key.days);
        const target = COLUMNS[at];
        if (target === undefined) return;
        setMove({ ...now, target });
        setSaid(t("board.over", { column: t(`board.${target}`) }));
      }
    };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", onPointerUp);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", onPointerUp);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [holding, setMove, t]);

  // The field stands where its words belong now, also while the text changes under it.
  const shown = typing && rebased(typing, text);

  /**
   * Writes what was typed and closes the field; refused, the field stays with its words. Left
   * instead of confirmed, there is no second try, so the words go where they belong now.
   */
  const finish = (value: string | null, leaving = false, text = props.text) => {
    const typing = typingRef.current;
    if (typing === null) return;
    const untouched = leaving && typing.kind === "edit" && value === typing.raw;
    const now = leaving && value !== null ? rebased({ ...typing, value }, text) : typing;
    if (value === null || untouched || (now.kind === "add" && value.trim() === "")) {
      setTyping(null);
      return;
    }
    const next =
      now.kind === "edit"
        ? editCard(now.base, now.line, value)
        : addCard(now.base, now.column, value);
    if (next !== now.base && !onChange(now.base, next)) {
      setTyping(rebased({ ...now, value }, text));
      return;
    }
    // The field for new cards stays for the next one.
    setTyping(now.kind === "add" && !leaving ? { ...now, base: next, value: "" } : null);
    // Left for somewhere else, the focus stays where the person went.
    if (now.kind === "edit" && !leaving) focusLine.current = now.line;
  };

  /** What stands in the open field, `null` without one. */
  const typedValue = () => {
    const now = typingRef.current;
    if (now === null) return null;
    return board.current?.querySelector<HTMLInputElement>(".board-field")?.value ?? now.value;
  };
  const cardsTyped: TypedCards = {
    waiting: () => {
      const now = typingRef.current;
      const value = typedValue();
      if (now === null || value === null) return false;
      return now.kind === "edit" ? value !== now.raw : value.trim() !== "";
    },
    take: (current) => {
      finish(typedValue(), true, current);
      return typingRef.current === null;
    },
    drop: () => {
      setTyping(null);
    },
  };
  const cardsTypedRef = useRef(cardsTyped);
  const textRef = useRef(text);
  useLayoutEffect(() => {
    cardsTypedRef.current = cardsTyped;
    textRef.current = text;
  });
  useLayoutEffect(() => {
    const own: TypedCards = {
      waiting: () => cardsTypedRef.current.waiting(),
      take: (current) => cardsTypedRef.current.take(current),
      drop: () => {
        cardsTypedRef.current.drop();
      },
    };
    if (typedRef !== undefined) typedRef.current = own;
    return () => {
      // Another view or a narrower window takes the board away: its words are the note's.
      if (own.waiting()) own.take(textRef.current);
      if (typedRef?.current === own) typedRef.current = null;
    };
  }, [typedRef]);

  /** Opens a field, unless words that were refused still stand in one: they come first. */
  const begin = (next: Typing) => {
    const words = typing?.value.trim() ?? "";
    const unsaved = words !== "" && !(typing?.kind === "edit" && words === typing.raw);
    if (unsaved) board.current?.querySelector<HTMLElement>(".board-field")?.focus();
    else setTyping(next);
  };

  const field = (open: Typing, label: string) => (
    <input
      // A new field after each added card, empty again.
      key={`${label}:${String(cards.length)}`}
      className="board-field"
      type="text"
      aria-label={label}
      defaultValue={open.value}
      autoFocus={active}
      onInput={(event) => {
        const { value } = event.currentTarget;
        const now = typingRef.current;
        setTyping(now && { ...now, value });
      }}
      onKeyDown={(event) => {
        if (endsComposition(event.nativeEvent)) return;
        if (event.key === "Enter") {
          event.preventDefault();
          finish(event.currentTarget.value);
        } else if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          if (open.kind === "add") focusAdd.current = open.column;
          else focusLine.current = open.line;
          finish(null);
        }
      }}
      onBlur={(event) => {
        if (!event.currentTarget.isConnected) return;
        finish(event.currentTarget.value, true);
      }}
    />
  );

  const dueChip = (card: Pick<Card, "due" | "done">) =>
    card.due !== null && (
      <span
        className={
          !card.done && card.due.date < localIso(new Date()) ? "board-due is-late" : "board-due"
        }
      >
        {props.due(card.due.date, card.due.time)}
      </span>
    );

  const carried = move.kind === "dragging" || move.kind === "carrying" ? move : null;

  return (
    <div
      ref={board}
      className="task-board"
      role="region"
      tabIndex={-1}
      aria-label={t("board.title")}
      onKeyDown={(event) => {
        if (event.target instanceof HTMLInputElement && event.target.type === "text") return;
        const step = matchHistoryKey(event, props.platform);
        if (step === null || !writable) return;
        event.preventDefault();
        props.onHistory(step);
      }}
    >
      <div className="board-head">
        <span id={hintId} className="board-hint">
          {cards.length === 0 ? t("board.empty") : t("board.hint")}
        </span>
        <button type="button" className="secondary-button" onClick={props.onClose}>
          {t("board.back")}
        </button>
      </div>
      <div className="board-columns">
        {COLUMNS.map((column) => {
          const own = cards.filter((card) => card.column === column);
          const over = carried !== null && carried.target === column && carried.from !== column;
          return (
            <section
              key={column}
              className={over ? "board-column is-target" : "board-column"}
              data-column={column}
              aria-label={name(column)}
            >
              <h3>
                {name(column)} <span className="board-count">{own.length}</span>
              </h3>
              <ul>
                {own.map((card) => (
                  <li
                    key={card.line}
                    className={carried?.item === card.line ? "board-card is-carried" : "board-card"}
                  >
                    {shown?.kind === "edit" && shown.line === card.line ? (
                      field(shown, t("board.edit"))
                    ) : (
                      <button
                        type="button"
                        className="board-card-main"
                        data-line={card.line}
                        aria-describedby={hintId}
                        disabled={!writable}
                        onPointerDown={(event) => {
                          dragged.current = false;
                          // A finger scrolls the board; a tap still edits.
                          if (event.button !== 0 || event.pointerType === "touch") return;
                          heldText.current = text;
                          event.currentTarget.setPointerCapture(event.pointerId);
                          setMove(press(card.line, column, event.clientX, event.clientY));
                        }}
                        onClick={(event) => {
                          if (dragged.current && event.detail !== 0) return;
                          const { line, raw } = card;
                          begin({
                            kind: "edit",
                            line,
                            raw,
                            column,
                            base: text,
                            value: raw,
                          });
                        }}
                        onKeyDown={(event: ReactKeyboardEvent) => {
                          if (event.repeat && matchCarryKey(event)?.kind === "drop") {
                            event.preventDefault();
                            return;
                          }
                          if (!matchPickUpKey(event)) return;
                          event.preventDefault();
                          heldText.current = text;
                          setMove(pickUp(card.line, column));
                          setSaid(t("board.picked", { title: card.title }));
                        }}
                        onKeyUp={(event) => {
                          // Space presses a button when let go: here it picks the card up.
                          if (matchPickUpKey(event)) event.preventDefault();
                        }}
                      >
                        <span className="board-card-title">{card.title}</span>
                        {dueChip(card)}
                      </button>
                    )}
                    {card.subtasks.length > 0 && (
                      <ul className="board-subtasks">
                        {card.subtasks.map((sub) => (
                          <li key={sub.line}>
                            <label>
                              <input
                                type="checkbox"
                                checked={sub.done}
                                disabled={!writable}
                                onChange={() => {
                                  const ticked = tickSubtask(text, sub.line, localIso(new Date()));
                                  if (write(ticked.text) && ticked.next !== null) {
                                    onRepeated(ticked.next);
                                  }
                                }}
                              />
                              <span>{sub.title}</span>
                              {dueChip(sub)}
                            </label>
                          </li>
                        ))}
                      </ul>
                    )}
                  </li>
                ))}
              </ul>
              {writable &&
                (shown?.kind === "add" && shown.column === column ? (
                  field(shown, t("board.addIn", { column: name(column) }))
                ) : (
                  <button
                    type="button"
                    className="board-add"
                    aria-label={t("board.addIn", { column: name(column) })}
                    onClick={() => {
                      begin({ kind: "add", column, base: text, value: "" });
                    }}
                  >
                    {t("board.add")}
                  </button>
                ))}
            </section>
          );
        })}
      </div>
      <span className="sr-only" role="status">
        {said}
      </span>
    </div>
  );
}
