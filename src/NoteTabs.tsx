// The tab strip of a sticky window with more than one note (ADR 0043), after the WAI-ARIA tabs
// pattern with manual activation: the arrow keys, Home and End move the focus, Enter or Space
// switches (which swaps the windows, so it never happens just by moving), Delete closes. A tab is
// moved by dragging it, or with Ctrl+Shift+PageUp and PageDown while it has the focus. The
// backend tells a window only the titles and colors of its own tabs.

import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";

import type { TabRow } from "./api";
import { noteTone, toneVariables, type Theme } from "./colors";
import { useT } from "./i18n";
import { CloseIcon } from "./icons";
import { matchMoveTabShortcut } from "./shortcuts";
import { clampShift, DRAG_START_PX, dropIndex, makeRoom, type TabBox } from "./tabDrag";
import { SymbolMark } from "./symbolIcons";

/** The text of the shown note, which each window has one of. */
export const PANEL_ID = "note-panel";
export const tabId = (tab: number | undefined) => `note-tab-${String(tab)}`;

/** A press on a tab, a drag once the pointer has moved far enough. */
interface Press {
  tab: number;
  from: number;
  boxes: TabBox[];
  /** The pointer's place in the strip's content, which may scroll meanwhile. */
  startX: number;
  shift: number;
  dragging: boolean;
}

interface Props {
  tabs: readonly TabRow[];
  theme: Theme;
  onSwitch: (tab: number) => void;
  /** `next`: the tab that takes the focus of one closed by key; without it the text does. */
  onClose: (tab: number, next?: number) => void;
  /** The tab goes to the place `to`, counted from 0. */
  onMove: (tab: number, to: number) => void;
  /** The plus button. It stands right after the last tab and stays in sight when they scroll. */
  newButton: ReactNode;
}

export function NoteTabs({ tabs, theme, onSwitch, onClose, onMove, newButton }: Props) {
  const t = useT();
  const strip = useRef<HTMLDivElement>(null);
  const active = tabs.find((row) => row.active)?.tab;
  const count = tabs.length;

  // A full strip scrolls: the shown tab stays in sight.
  useEffect(() => {
    // The whole tab, its cross included.
    strip.current?.querySelector(".note-tab.on")?.scrollIntoView({
      block: "nearest",
      inline: "nearest",
    });
  }, [active, count]);

  const press = useRef<Press | null>(null);
  const [drag, setDrag] = useState<Press | null>(null);
  /** The click that ends a drag switches nothing. */
  const dropped = useRef(false);
  const endPress = () => {
    press.current = null;
    setDrag(null);
  };

  // Moving a tab in the page takes the focus from it.
  const refocus = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (refocus.current === null) return;
    document.getElementById(tabId(refocus.current))?.focus();
    refocus.current = null;
  }, [tabs]);

  const startPress = (event: React.PointerEvent<HTMLDivElement>) => {
    dropped.current = false;
    const list = event.currentTarget;
    if (event.button !== 0 || !(event.target instanceof Element)) return;
    const name = event.target.closest(".note-tab-name");
    const all = [...list.querySelectorAll<HTMLElement>(".note-tab")];
    const from = all.findIndex((tab) => name !== null && tab.contains(name));
    const row = tabs[from];
    if (!row) return;
    press.current = {
      tab: row.tab,
      from,
      boxes: all.map((tab) => ({ left: tab.offsetLeft, width: tab.offsetWidth })),
      startX: event.clientX + list.scrollLeft,
      shift: 0,
      dragging: false,
    };
  };

  const movePress = (event: React.PointerEvent<HTMLDivElement>) => {
    const now = press.current;
    if (!now) return;
    const list = event.currentTarget;
    // Let go outside before it became a drag, or the tabs changed under it.
    if (
      event.buttons === 0 ||
      tabs.length !== now.boxes.length ||
      tabs[now.from]?.tab !== now.tab
    ) {
      endPress();
      return;
    }
    if (!now.dragging) {
      if (Math.abs(event.clientX + list.scrollLeft - now.startX) < DRAG_START_PX) return;
      // Only now: a captured pointer would take the click from the tab's button.
      list.setPointerCapture(event.pointerId);
    }
    // A full strip scrolls along at its ends.
    const edge = list.getBoundingClientRect();
    if (event.clientX < edge.left + 12) list.scrollLeft -= 12;
    else if (event.clientX > edge.right - 12) list.scrollLeft += 12;
    const shift = clampShift(now.boxes, now.from, event.clientX + list.scrollLeft - now.startX);
    press.current = { ...now, shift, dragging: true };
    setDrag(press.current);
  };

  const drop = () => {
    const now = press.current;
    endPress();
    if (!now?.dragging) return;
    dropped.current = true;
    const to = dropIndex(now.boxes, now.from, now.shift);
    if (to !== now.from && tabs[now.from]?.tab === now.tab) onMove(now.tab, to);
  };

  const shiftOf = (at: number): number => {
    if (!drag) return 0;
    if (at === drag.from) return drag.shift;
    return makeRoom(drag.boxes, drag.from, dropIndex(drag.boxes, drag.from, drag.shift), at);
  };

  const move = (event: React.KeyboardEvent<HTMLDivElement>) => {
    const all = [...event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]')];
    const at = all.findIndex((tab) => tab === event.target);
    if (at < 0) return;
    if (event.key === "Delete") {
      const row = tabs[at];
      if (row) {
        event.preventDefault();
        onClose(row.tab, (tabs[at + 1] ?? tabs[at - 1])?.tab);
      }
      return;
    }
    const step = matchMoveTabShortcut(event);
    if (step !== null) {
      event.preventDefault();
      const row = tabs[at];
      const to = at + step;
      if (!row || to < 0 || to >= all.length) return;
      refocus.current = row.tab;
      onMove(row.tab, to);
      return;
    }
    const next = {
      ArrowLeft: (at + all.length - 1) % all.length,
      ArrowRight: (at + 1) % all.length,
      Home: 0,
      End: all.length - 1,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    const target = all[next];
    target?.focus();
    // The whole tab, its cross included, not only the button that took the focus.
    target?.parentElement?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };

  return (
    <div className="note-tabs">
      <div
        ref={strip}
        className={drag ? "note-tab-list dragging" : "note-tab-list"}
        role="tablist"
        aria-label={t("note.tabs")}
        onKeyDown={move}
        onPointerDown={startPress}
        onPointerMove={movePress}
        onPointerUp={drop}
        onPointerCancel={endPress}
        onClickCapture={(event) => {
          if (!dropped.current) return;
          dropped.current = false;
          event.stopPropagation();
        }}
        onWheel={(event) => {
          // With Ctrl the wheel changes the text size (ADR 0042).
          if (!event.ctrlKey) event.currentTarget.scrollLeft += event.deltaY;
        }}
      >
        {tabs.map((row, at) => {
          const title = row.title === "" ? t("notes.untitled") : row.title;
          // Each tab wears its own note's tone, not that of the note shown.
          const style: CSSProperties = toneVariables(noteTone(row.color, theme));
          const shift = shiftOf(at);
          if (shift !== 0) style.transform = `translateX(${String(shift)}px)`;
          return (
            <div
              key={row.tab}
              role="presentation"
              className={["note-tab", row.active && "on", drag?.tab === row.tab && "dragged"]
                .filter(Boolean)
                .join(" ")}
              style={style}
            >
              <button
                type="button"
                role="tab"
                id={tabId(row.tab)}
                aria-controls={row.active ? PANEL_ID : undefined}
                className="note-tab-name"
                aria-selected={row.active}
                aria-keyshortcuts="Control+Shift+PageUp Control+Shift+PageDown"
                tabIndex={row.active ? 0 : -1}
                title={title}
                onClick={() => {
                  onSwitch(row.tab);
                }}
              >
                <span className="note-tab-title">
                  <SymbolMark symbol={row.symbol} size={12} />
                  {title}
                </span>
              </button>
              <button
                type="button"
                className="note-tab-close"
                tabIndex={-1}
                title={t("note.closeTab", { title })}
                aria-label={t("note.closeTab", { title })}
                onClick={() => {
                  onClose(row.tab);
                }}
              >
                <CloseIcon size={11} />
              </button>
            </div>
          );
        })}
      </div>
      {newButton}
    </div>
  );
}
