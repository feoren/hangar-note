// The notes side by side in the look "hangar" (ADR 0071): one to four panes in a snap layout, the
// splitters between them, and the bar with the layouts while a note is dragged over them or its
// place is chosen. One note alone looks as it always did. After the panes of Hangar's terminals.
//
// The panes stand in the page in the order of their numbers, not of their zones: moving an element
// in the page would lose its scroll position and the focus. F6 goes through them as they are seen.

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { zoneOf } from "./arrangement";
import { colorName, noteTone, openNoteVariables } from "./colors";
import { edgeDot } from "./edgeDot";
import { FocusLeave } from "./FocusLeave";
import {
  CloseIcon,
  CollapseIcon,
  DesktopIcon,
  ExpandIcon,
  MoreIcon,
  PlusIcon,
  TaskIcon,
} from "./icons";
import { Intro } from "./Intro";
import { KeysList } from "./KeysDialog";
import { LayoutPicture } from "./LayoutGlyph";
import { LookSwitch } from "./LookSwitch";
import {
  HangarWaitingMark,
  HeldPanel,
  NoteFooter,
  NotePage,
  OnDesktopPanel,
  PreviewToggle,
  Progress,
  RenameField,
  UnsavedMark,
} from "./NoteParts";
import { followRoom } from "./pageRoom";
import { paneBox } from "./paneBox";
import { fitsArea, ratiosFor, ratiosInArea, type AreaSize } from "./paneRatios";
import { PaneSplitters } from "./PaneSplitters";
import { paneShortcutLabel } from "./shortcuts";
import { SnapBar } from "./SnapBar";
import { placeName, sameTarget, zoneRect, type LayoutId, type SnapTarget } from "./snapLayouts";
import { SymbolMark } from "./symbolIcons";
import type { NotePane } from "./useNotePane";
import { PLATFORM, type NotesModel } from "./useNotesArea";

/** The size of the area, `null` until it is measured (and in a page without a layout). */
function useAreaSize() {
  const area = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<AreaSize | null>(null);
  useLayoutEffect(() => {
    const element = area.current;
    if (element === null) return;
    const measure = () => {
      const { width, height } = element.getBoundingClientRect();
      if (width > 0 && height > 0) {
        setSize((old) => (old?.width === width && old.height === height ? old : { width, height }));
      }
    };
    measure();
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    observer?.observe(element);
    return () => {
      observer?.disconnect();
    };
  }, []);
  return { area, size };
}

export function NotePanes({ m, openPalette }: { m: NotesModel; openPalette: () => void }) {
  const { t, side } = m;
  const { arrangement, several, layoutRatios } = side;
  const { layout } = arrangement;
  const { area, size } = useAreaSize();
  const inArea = (each: LayoutId) =>
    size === null
      ? ratiosFor(side.ratios, each)
      : ratiosInArea(each, ratiosFor(side.ratios, each), size);
  const ratios = inArea(layout);
  const fits = !several || size === null || fitsArea(layout, ratios, size);
  /** One pane fills the area: the note alone, made large, no room, or the focus mode (ADR 0063). */
  const whole = !several || arrangement.large || !fits || m.focusMode;

  const { setAlone } = side;
  const alone = !fits || m.focusMode;
  useLayoutEffect(() => {
    setAlone(alone);
  }, [alone, setAlone]);

  // A layout chosen that has no room says so; a window made smaller explains itself.
  const { asked, sayNoRoom } = side;
  const told = useRef(asked);
  useEffect(() => {
    if (size === null || told.current === asked) return;
    told.current = asked;
    if (!fits) sayNoRoom();
  }, [asked, fits, sayNoRoom, size]);

  const focusZone = zoneOf(arrangement, arrangement.focus) ?? 0;
  const [preview, setPreview] = useState<SnapTarget | null>(null);
  const aim = m.drag?.aim;
  const mark = aim?.over === true ? aim.target : side.picking ? preview : null;
  const markBox =
    mark === null
      ? null
      : // The pane in sight takes the note while the others have no room.
        whole && several && !arrangement.large && mark.layout === layout
        ? paneBox("single", 0, [])
        : paneBox(
            mark.layout,
            mark.zone,
            mark.layout === layout ? layoutRatios : inArea(mark.layout),
          );

  const closePicker = () => {
    side.setPicking(false);
    setPreview(null);
    requestAnimationFrame(() => {
      const active = document.activeElement;
      if (active !== null && active !== document.body) return;
      document.querySelector<HTMLElement>(".note-pane[data-active] .layout-button")?.focus();
    });
  };

  return (
    <div ref={area} className={whole ? "note-panes" : "note-panes split"} data-panes={layout}>
      {side.panes
        .filter((pane) => arrangement.slots.includes(pane.index))
        .map((pane) => {
          const zone = zoneOf(arrangement, pane.index) ?? 0;
          const active = pane.index === arrangement.focus;
          const rect = zoneRect(layout, zone, ratios);
          return (
            <Pane
              key={pane.index}
              m={m}
              pane={pane}
              openPalette={openPalette}
              active={active}
              whole={whole}
              corner={whole || (rect.y === 0 && rect.x + rect.width > 0.999)}
              zone={zone}
              // Out of sight it keeps its place, so nothing in it moves.
              box={whole && active ? undefined : paneBox(layout, zone, ratios)}
            />
          );
        })}
      {!whole && layout !== "single" && (
        <PaneSplitters
          layout={layout}
          ratios={ratios}
          onChange={(next) => {
            side.changeRatios(layout, next);
          }}
          onReset={() => {
            side.resetRatios(layout);
          }}
        />
      )}
      {mark !== null && markBox !== null && (
        <div className="snap-preview" style={{ ...markBox }} aria-hidden="true">
          {aim?.over === true && <span className="snap-preview-label">{t("snap.showHere")}</span>}
        </div>
      )}
      {aim?.over === true ? (
        <SnapBar mode="drag" current={layout} ratios={side.ratios} highlight={aim.target} />
      ) : (
        side.picking && (
          <SnapBar
            mode="pick"
            current={layout}
            ratios={side.ratios}
            initial={{ layout, zone: focusZone }}
            title={m.shownTitle === "" ? t("notes.noteLabel") : m.shownTitle}
            onActive={(target) => {
              setPreview((old) => (sameTarget(old, target) ? old : target));
            }}
            onPick={(target) => {
              setPreview(null);
              side.pickTarget(target);
            }}
            onClose={closePicker}
          />
        )
      )}
    </div>
  );
}

function Pane({
  m: area,
  pane,
  openPalette,
  active,
  whole,
  corner,
  zone,
  box,
}: {
  m: NotesModel;
  pane: NotePane;
  openPalette: () => void;
  /** The focused pane: the keys, the menus and the chat act on it. */
  active: boolean;
  /** The focused pane fills the area. */
  whole: boolean;
  /** At the top right, where the look switch has its place. */
  corner: boolean;
  zone: number;
  box: ReturnType<typeof paneBox> | undefined;
}) {
  const { t, side } = area;
  // The parts of an open note read one model; here it is this pane's (paneFields.ts).
  const m: NotesModel = {
    ...area,
    ...area.paneFields(pane),
    menuOpen: active ? area.menuOpen : () => false,
  };
  const { note } = m;
  const { several } = side;
  const { layout } = side.arrangement;
  const tone = note === null ? null : openNoteVariables(noteTone(note.color, m.theme), m.noteTint);
  const title = m.shownTitle === "" ? t("notes.noteLabel") : m.shownTitle;
  const place = placeName(t, layout, zone);
  const label = !several
    ? title
    : note === null
      ? place
      : t("snap.zoneLabel", { layout: title, zone: place });
  /** The pane under a press or the focus is the focused one before anything in it happens. */
  const come = () => {
    // A window that goes narrow now shows this note, not the list.
    if (note !== null) m.showNoteWhenNarrow();
    if (!active) side.focusPane(pane.index);
  };
  const hidden = whole && !active;
  return (
    <section
      className={[
        "note-pane hangar-editor",
        ...(several ? ["in-split"] : []),
        ...(whole ? [] : ["framed"]),
        ...(hidden ? ["behind"] : []),
      ].join(" ")}
      aria-label={label}
      data-pane={pane.index}
      data-active={active ? "" : undefined}
      data-tint={note === null ? undefined : m.noteTint}
      inert={hidden}
      style={{ ...tone?.pane, ...box }}
      onPointerDownCapture={come}
      onFocusCapture={come}
      onClickCapture={() => {
        // A click without a press before it (a screen reader's): the menus below read the focused note.
        if (!active) flushSync(come);
      }}
    >
      {note === null ? (
        several ? (
          <EmptyPane m={m} pane={pane} active={active} corner={corner} />
        ) : (
          <NoNote m={m} openPalette={openPalette} />
        )
      ) : (
        <PaneHead m={m} pane={pane} active={active} corner={corner} tone={tone?.head} />
      )}
      <HeldPanel m={m} />
      <OnDesktopPanel m={m} />
      <div className="note-body" ref={followRoom} hidden={note === null || note.onDesktop}>
        <NotePage m={m} heading={false} />
      </div>
      <NoteFooter m={m} />
    </section>
  );
}

/** The one pane without a note: how to begin, as ever. */
function NoNote({ m, openPalette }: { m: NotesModel; openPalette: () => void }) {
  const { t, writable, emptyMode } = m;
  return (
    <>
      <div className="pane-tools">
        <LookSwitch m={m} />
      </div>
      {m.introShown ? (
        <Intro m={m} openPalette={openPalette} extras={false} />
      ) : emptyMode && writable ? (
        <div className="hangar-keys">
          <h2>{t("menu.keys")}</h2>
          <KeysList m={m} />
        </div>
      ) : (
        <div className="note-placeholder">
          <p>{t(writable ? "notes.pick" : "notes.pickReadOnly")}</p>
        </div>
      )}
    </>
  );
}

/** A pane that waits for a note, beside others. */
function EmptyPane({
  m,
  pane,
  active,
  corner,
}: {
  m: NotesModel;
  pane: NotePane;
  active: boolean;
  corner: boolean;
}) {
  const { t } = m;
  return (
    <>
      <div className="hangar-head">
        <span className="hangar-title" />
        <PaneTools m={m} pane={pane} active={active} corner={corner} />
      </div>
      <div className="note-placeholder pane-empty">
        <p>{t("panes.empty")}</p>
        {m.canCreate && (
          <button type="button" className="secondary-button" onClick={m.newNote}>
            <PlusIcon size={14} />
            {t("notes.new")}
          </button>
        )}
      </div>
    </>
  );
}

/** The end of every head: the layout, and beside other notes the room and the way out. */
function PaneTools({
  m,
  pane,
  active,
  corner,
}: {
  m: NotesModel;
  pane: NotePane;
  active: boolean;
  corner: boolean;
}) {
  const { t, side } = m;
  const { arrangement, several } = side;
  const large = arrangement.large && active;
  return (
    <>
      <button
        type="button"
        className="icon-button layout-button"
        aria-label={t("snap.choose")}
        title={t("snap.choose")}
        aria-haspopup="dialog"
        aria-expanded={active && side.picking}
        onClick={() => {
          side.setPicking(!side.picking);
        }}
      >
        <LayoutPicture
          layout={arrangement.layout}
          ratios={side.layoutRatios}
          zone={zoneOf(arrangement, pane.index)}
        />
      </button>
      {several && (
        <>
          {!side.alone && pane.note !== null && (
            <button
              type="button"
              className={
                large ? "icon-button toggle on pane-large" : "icon-button toggle pane-large"
              }
              aria-pressed={large}
              aria-label={t("panes.large")}
              title={`${t(large ? "panes.small" : "panes.large")} (${paneShortcutLabel("large", PLATFORM, t)})`}
              onClick={() => {
                side.toggleLarge(pane.index);
              }}
            >
              {large ? <CollapseIcon /> : <ExpandIcon />}
            </button>
          )}
          <button
            type="button"
            className="icon-button"
            aria-label={t("panes.close")}
            title={t("panes.close")}
            onClick={() => {
              side.closePane(pane.index);
            }}
          >
            <CloseIcon />
          </button>
        </>
      )}
      {corner && (
        <span className="head-look">
          <span className="bar-divider" aria-hidden="true" />
          <LookSwitch m={m} />
        </span>
      )}
      {corner && <FocusLeave m={m} />}
    </>
  );
}

function PaneHead({
  m,
  pane,
  active,
  corner,
  tone,
}: {
  m: NotesModel;
  pane: NotePane;
  active: boolean;
  corner: boolean;
  tone: React.CSSProperties | undefined;
}) {
  const { t, note, writable, stats, side } = m;
  if (note === null) return null;
  const { several } = side;
  return (
    <div
      className="hangar-head"
      style={tone}
      // A pane's head is its handle, as in Hangar: dragged it moves the note to another place, a
      // double click makes it large. Its buttons keep their own presses.
      onPointerDown={
        several
          ? (event) => {
              if (!onControl(event.target)) m.paneDragProps(pane).onPointerDown(event);
            }
          : undefined
      }
      onDoubleClick={
        several
          ? (event) => {
              if (!onControl(event.target)) side.toggleLarge(pane.index);
            }
          : undefined
      }
    >
      {m.renaming ? (
        <RenameField m={m} className="hangar-rename" />
      ) : (
        <h2 className="hangar-title" data-own={m.titleShown ? "" : undefined}>
          {several ? (
            // F2 and "Rename" rename it: one click here only means this note.
            <span
              className="note-title"
              title={side.alone ? m.shownTitle : `${m.shownTitle}\n${t("panes.largeHint")}`}
            >
              <SymbolMark symbol={note.symbol} size={16} />
              {m.shownTitle}
            </span>
          ) : (
            <button
              type="button"
              className="note-title"
              disabled={note.id === null || note.onDesktop || !writable}
              title={note.id === null ? undefined : `${m.shownTitle}\n${t("notes.renameHint")}`}
              onClick={() => {
                m.setRenaming(true);
              }}
            >
              <span>
                <SymbolMark symbol={note.symbol} size={16} />
                {m.shownTitle}
              </span>
            </button>
          )}
        </h2>
      )}
      {stats.progress.total > 0 && !note.onDesktop && (
        <span className="hangar-progress">
          <TaskIcon size={14} />
          <Progress m={m} done={stats.progress.done} total={stats.progress.total} />
        </span>
      )}
      {note.id !== null && (
        <button
          type="button"
          className="icon-button head-color"
          aria-label={t("notes.color")}
          title={colorName(note.color, m.colorNames, t)}
          aria-haspopup="menu"
          aria-expanded={m.menuOpen("noteColor")}
          onClick={(event) => {
            m.toggleMenu("noteColor", event);
          }}
        >
          {/* The edge tone: the swatch tone would vanish on the header, which is its own tone. */}
          <span className="color-dot" style={edgeDot(noteTone(note.color, m.theme).edge)} />
        </button>
      )}
      <HangarWaitingMark m={m} />
      <UnsavedMark m={m} />
      <span className="head-extra">
        <PreviewToggle m={m} />
        {note.id !== null && !note.onDesktop && (
          <button
            type="button"
            className="secondary-button hangar-desktop"
            aria-label={t("notes.toDesktop")}
            title={t("notes.toDesktopHint")}
            onClick={() => void m.putOnDesktop()}
          >
            <DesktopIcon size={14} />
            <span className="ghost-label">{t("notes.toDesktop")}</span>
          </button>
        )}
      </span>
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
      <PaneTools m={m} pane={pane} active={active} corner={corner} />
    </div>
  );
}

function onControl(target: EventTarget): boolean {
  return target instanceof Element && target.closest("button, input, [role='radiogroup']") !== null;
}
