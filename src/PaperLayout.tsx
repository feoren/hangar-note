// Look "paper" (direction B, ADR 0004): every note is a card in its own soft color, lying freely on
// a board like slips on a table (CardBoard.tsx, ADR 0039); checklists can be ticked right on the
// card. Beside the sidebar (Sidebar.tsx) the search, "+" and the look switch sit at the top of the
// board. A note opens, only by choice (paperSheet.ts), as a sheet over the board (a modal dialog):
// Escape or the close button closes it, and the focus goes back to its card. While a sheet is open, notices float at its bottom (else at the window's, NotesArea.tsx).
// One column in a room below 560 px.

import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { CardBoard, type CardProps } from "./CardBoard";
import { CardModeSwitch } from "./CardModeSwitch";
import { colorName, noteTone, toneVariables } from "./colors";
import { CloseIcon, DesktopIcon, MoreIcon, TidyIcon } from "./icons";
import { edgeDot } from "./HangarLayout";
import { FocusLeave } from "./FocusLeave";
import { Intro } from "./Intro";
import { LookSwitch } from "./LookSwitch";
import {
  HeldPanel,
  ListMessages,
  ListTop,
  NoteFooter,
  NotePage,
  OnDesktopPanel,
  PreviewToggle,
  RowMeta,
  SelectionBar,
  HangarWaitingMark,
  UnsavedMark,
  Welcome,
} from "./NoteParts";
import { noteKey } from "./notes";
import { followRoom } from "./pageRoom";
import { SharedGroup } from "./SharedGroup";
import { SortButton } from "./SortButton";
import { cardLines } from "./noteText";
import { keepTabIn } from "./sheetFocus";
import { type NotesModel } from "./useNotesArea";
import { endsComposition } from "./shortcuts";
import { SymbolMark } from "./symbolIcons";
import { NotePicture } from "./NotePicture";

/** Where a cut card body starts to fade out, in px from its top (`.card-body.is-cut`). */
const CARD_FADE_START = 156;

/**
 * The first line of a card body that lies beyond its edge, or `null` while everything fits. Only
 * a body that really overflows is cut (and fades out); in it, a line whose middle lies in the fade
 * or below is no longer shown, so its checkbox is no Tab stop.
 */
function firstCutLine(body: HTMLElement): number | null {
  if (body.scrollHeight <= body.clientHeight) return null;
  const lines = Array.from(body.children).filter((line) => line instanceof HTMLElement);
  const at = lines.findIndex((line) => line.offsetTop + line.offsetHeight / 2 > CARD_FADE_START);
  return at === -1 ? lines.length : at;
}

export function PaperLayout({ m, openPalette }: { m: NotesModel; openPalette: () => void }) {
  const { t, note, emptyMode } = m;
  const sheet = useRef<HTMLElement>(null);
  const close = useRef<HTMLButtonElement>(null);
  const openKey = note === null ? null : `${note.folder.path ?? ""}\n${note.id ?? ""}`;

  // A sheet that opens without the focus in it (a note on the desktop) takes it on its close
  // button, so the keyboard is never left behind on the hidden grid.
  useEffect(() => {
    if (openKey === null) return;
    const frame = requestAnimationFrame(() => {
      const active = document.activeElement;
      if (!(active instanceof Node && sheet.current?.contains(active))) close.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [openKey]);

  const onSheetKey = (event: React.KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape" && !event.defaultPrevented) {
      // The focus mode ends first (NotesArea.tsx); the sheet stays.
      if (m.focusMode || endsComposition(event.nativeEvent)) return;
      event.preventDefault();
      void m.backToList();
      return;
    }
    keepTabIn(event);
  };

  return (
    <div className={emptyMode ? "notes-area layout-paper is-empty" : "notes-area layout-paper"}>
      <div className="paper-room" inert={note !== null}>
        <ListTop
          m={m}
          className="paper-top"
          end={
            <>
              <TidyButton m={m} />
              <CardModeSwitch m={m} />
              <LookSwitch m={m} />
            </>
          }
        />
        {m.introShown ? (
          <Intro m={m} openPalette={openPalette} />
        ) : emptyMode ? (
          <Welcome m={m} mark={<PaperStack m={m} />} />
        ) : (
          <>
            <section className="paper-board" aria-label={t("notes.list")}>
              {/* Not in the head: there it would take the search's room. */}
              <div className="paper-order">
                <SortButton m={m} />
              </div>
              <ListMessages m={m} />
              <CardBoard m={m} card={Card} />
              <SharedGroup m={m} />
            </section>
            <SelectionBar m={m} />
          </>
        )}
      </div>

      {note !== null && (
        <>
          <div className="paper-scrim" aria-hidden="true" onClick={() => void m.backToList()} />
          <section
            ref={sheet}
            className="note-pane paper-sheet"
            role="dialog"
            aria-modal="true"
            aria-label={m.shownTitle === "" ? t("notes.noteLabel") : m.shownTitle}
            style={toneVariables(noteTone(note.color, m.theme))}
            onKeyDown={onSheetKey}
          >
            <div className="sheet-head">
              {note.id !== null && (
                <button
                  type="button"
                  className="icon-button"
                  aria-label={t("notes.color")}
                  title={colorName(note.color, m.colorNames, t)}
                  aria-haspopup="menu"
                  aria-expanded={m.menuOpen("noteColor")}
                  onClick={(event) => {
                    m.toggleMenu("noteColor", event);
                  }}
                >
                  <span className="color-dot" style={edgeDot(noteTone(note.color, m.theme).edge)} />
                </button>
              )}
              <span className="sheet-fill" />
              <HangarWaitingMark m={m} />
              <UnsavedMark m={m} />
              <PreviewToggle m={m} />
              {note.id !== null && !note.onDesktop && (
                <button
                  type="button"
                  className="secondary-button sheet-desktop"
                  aria-label={t("notes.toDesktop")}
                  title={t("notes.toDesktopHint")}
                  onClick={() => void m.putOnDesktop()}
                >
                  <DesktopIcon />
                  <span className="ghost-label">{t("notes.toDesktop")}</span>
                </button>
              )}
              <button
                type="button"
                className="icon-button"
                aria-label={t("notes.more")}
                title={t("notes.more")}
                aria-haspopup="menu"
                aria-expanded={m.menuOpen("noteActions")}
                disabled={note.id === null}
                onClick={(event) => {
                  m.toggleMenu("noteActions", event);
                }}
              >
                <MoreIcon />
              </button>
              <button
                ref={close}
                type="button"
                className="icon-button"
                data-action="back"
                aria-label={t("notes.closeSheet")}
                title={t("notes.closeSheet")}
                onClick={() => void m.backToList()}
              >
                <CloseIcon />
              </button>
              <FocusLeave m={m} />
            </div>
            <HeldPanel m={m} />
            <OnDesktopPanel m={m} />
            <div className="note-body" ref={followRoom} hidden={note.onDesktop}>
              <NotePage m={m} />
            </div>
            <NoteFooter m={m} />
            <div className="notice-float sheet-notice">{m.noticeSlot}</div>
          </section>
        </>
      )}
    </div>
  );
}

/**
 * "Tidy up cards" (ADR 0039): the cards shown go back into the columns, with "Undo". There only while
 * one of them has a place of its own, and not on a fixed board, where nothing moves the cards.
 */
function TidyButton({ m }: { m: NotesModel }) {
  const { t, cards, cardMode, visible } = m;
  if (!cards.free || cardMode === "fixed" || visible.every((row) => row.card === null)) return null;
  return (
    <button
      type="button"
      className="icon-button cards-tidy"
      aria-label={t("cards.tidy")}
      title={t("cards.tidy")}
      onClick={() => {
        cards.tidy(visible);
        // The button goes with the last place: the focus stays with the cards.
        m.focusCurrentRow();
      }}
    >
      <TidyIcon />
    </button>
  );
}

/**
 * One note as a card: its title opens it as a sheet, its checklist can be ticked in place, its
 * tools (on the desktop, the note's menu) show on hover and focus. Only the current card is a Tab
 * stop; the arrow keys move between cards.
 */
function Card({ m, row, index, seat }: CardProps) {
  const { t, writable } = m;
  const { attach, className, style, nearest, onMoveKey } = seat;
  const key = noteKey(row);
  const tabStop = key === m.rovingKey ? 0 : -1;
  const lines = row.preview === null ? [] : cardLines(row.preview, row.title);
  const canTick = writable && !row.onDesktop;
  const body = useRef<HTMLDivElement>(null);
  const [cutAt, setCutAt] = useState<number | null>(null);

  // Measured before the paint and again whenever the body changes its size (another width wraps
  // the lines differently); the fade itself changes no size, so measuring never loops.
  useLayoutEffect(() => {
    const element = body.current;
    if (element === null) return;
    const measure = () => {
      setCutAt(firstCutLine(element));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [row.preview, row.excerpt]);

  const bodyClass = cutAt === null ? "card-body" : "card-body is-cut";
  return (
    <li
      ref={attach}
      className={["card", m.selection.isSelected(row) ? "selected" : "", className]
        .filter((name) => name !== "")
        .join(" ")}
      style={{ ...toneVariables(noteTone(row.color, m.theme)), ...style }}
      onContextMenu={(event) => {
        m.onRowContextMenu(row, event);
      }}
      {...m.rowDragProps(row)}
    >
      <h2 className="card-title">
        <button
          type="button"
          className="note-row card-open"
          tabIndex={tabStop}
          ref={m.registerRow(key)}
          title={row.folder.path ?? t("notes.general")}
          onFocus={() => {
            m.setFocusKey(key);
          }}
          onClick={(event) => {
            m.onRowClick(row, event);
          }}
          onKeyDown={(event) => {
            if (!onMoveKey(event)) m.onRowKeyDown(row, index, event, nearest);
          }}
          onKeyUp={m.selection.onKeyUp}
        >
          <span className="note-row-title">
            <SymbolMark symbol={row.symbol} />
            {row.title}
          </span>
          {/* The check mark shows in the card's marks below; the button's name carries the state. */}
          {m.selection.isSelected(row) && (
            <span className="sr-only">{t("selection.selected")}</span>
          )}
        </button>
      </h2>
      {m.listPictures && row.picture !== undefined && (
        <NotePicture note={row} className="card-picture" />
      )}
      {lines.length > 0 ? (
        <div ref={body} className={bodyClass}>
          {lines.map((line, at) =>
            line.kind === "task" ? (
              <label
                key={`task-${String(line.line)}`}
                className={line.done ? "card-task done" : "card-task"}
                title={canTick ? undefined : t(row.onDesktop ? "notes.onDesktop" : "notes.task")}
              >
                <input
                  type="checkbox"
                  checked={line.done}
                  disabled={!canTick}
                  tabIndex={cutAt !== null && at >= cutAt ? -1 : tabStop}
                  onChange={() => {
                    m.toggleRowTask(row, line.line, line.source);
                  }}
                />
                <span>{line.text}</span>
              </label>
            ) : line.kind === "bullet" ? (
              <p key={`line-${String(at)}`} className="card-bullet">
                <span aria-hidden="true">{line.marker}</span>
                <span>{line.text}</span>
              </p>
            ) : (
              <p
                key={`line-${String(at)}`}
                className={line.kind === "heading" ? "card-heading" : "card-text"}
              >
                {line.text}
              </p>
            ),
          )}
        </div>
      ) : (
        row.excerpt !== "" && (
          <div ref={body} className={bodyClass}>
            <p className="card-text">{row.excerpt}</p>
          </div>
        )
      )}
      <div className="card-meta">
        <RowMeta m={m} row={row} selectedText={false} />
      </div>
      <div className="card-tools">
        <button
          type="button"
          className="icon-button"
          tabIndex={tabStop}
          aria-label={t(row.onDesktop ? "notes.bringToFront" : "notes.toDesktop")}
          title={t(row.onDesktop ? "notes.bringToFront" : "notes.toDesktopHint")}
          onClick={() => {
            m.rowToDesktop(row);
          }}
        >
          <DesktopIcon />
        </button>
        <button
          type="button"
          className="icon-button"
          tabIndex={tabStop}
          aria-label={t("notes.actionsFor", { title: row.title })}
          title={t("notes.more")}
          aria-haspopup="menu"
          aria-expanded={m.menuOpen("row", row)}
          onClick={(event) => {
            m.openRowMenu(row, event.currentTarget);
          }}
        >
          <MoreIcon />
        </button>
      </div>
    </li>
  );
}

/** The picture of the empty paper look: three slips on the table. */
function PaperStack({ m }: { m: NotesModel }) {
  return (
    <div className="paper-stack" aria-hidden="true">
      {(["mint", "lemon", "sky"] as const).map((color) => (
        <span key={color} style={toneVariables(noteTone(color, m.theme))} />
      ))}
    </div>
  );
}
