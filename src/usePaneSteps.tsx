// What the person does with the notes side by side (ADR 0071): choose a layout, open a note beside,
// drop one onto a pane, close and enlarge a pane, go from one to the next. The panes themselves and
// their saving are useNotePanes.tsx; what is drawn is NotePanes.tsx.

import { useCallback, useEffect, useRef, useState } from "react";

import {
  arranged,
  besideTarget,
  closed,
  focusStepped,
  largeToggled,
  placed,
  zoneOf,
} from "./arrangement";
import type { Translate } from "./i18n";
import type { NoteRef } from "./notes";
import type { Notice } from "./NoticeSlot";
import type { PanesShown } from "./paneAim";
import type { PanePlacement } from "./paneGlyph";
import { currentPlatform, endsComposition, matchPaneShortcut } from "./shortcuts";
import type { LayoutId, SnapTarget } from "./snapLayouts";
import type { NotePane } from "./useNotePane";
import type { useNotePanes } from "./useNotePanes";
import type { View } from "./useNotesArea";

const PLATFORM = currentPlatform();

/** The focus into a pane once it is drawn: into its text, or onto the first thing to do there. */
export function focusInto(index: number): void {
  requestAnimationFrame(() => {
    const pane = document.querySelector<HTMLElement>(`[data-pane="${String(index)}"]`);
    if (pane === null) return;
    const wanted = [
      ".note-preview",
      ".task-board",
      ".note-editor:not([hidden]) .cm-content",
      ".on-desktop button",
      ".pane-empty button",
      "button",
    ];
    for (const each of wanted) {
      const found = pane.querySelector<HTMLElement>(each);
      if (found === null || found.closest("[hidden]") !== null) continue;
      found.focus({ preventScroll: true });
      return;
    }
  });
}

interface StepsEnv {
  t: Translate;
  view: View;
  side: ReturnType<typeof useNotePanes>;
  openNote: (
    ref: NoteRef,
    focus: boolean,
    byPerson?: boolean,
    quiet?: boolean,
    at?: SnapTarget,
  ) => Promise<void>;
  emptyPane: (pane: NotePane) => void;
  inform: (notice: Notice) => void;
}

export function usePaneSteps({ t, view, side, openNote, emptyPane, inform }: StepsEnv) {
  const { arrange, arrangement, focused, focusPane, now, paneNow, panes, put, several } = side;
  const { aloneRef, alone, filled, taken, paneWith, layoutRatios } = side;
  /**
   * Whether notes can stand side by side here: hangar's look with its list beside the note. The
   * layout says so (NotesArea.tsx); where it does not, one note shows as ever.
   */
  const [offered, setOffered] = useState(false);
  /** The bar with the layouts is open for the focused note. */
  const [picking, setPicking] = useState(false);

  /** Counts the layouts the person asked for: one without room says so (NotePanes.tsx). */
  const [asked, setAsked] = useState(0);
  const askedFrom = (before: LayoutId) => {
    if (now.current.layout !== before) setAsked((count) => count + 1);
  };

  const chooseLayout = (layout: LayoutId) => {
    const from = now.current.layout;
    void arrange((before) => arranged(before, layout, filled)).then((done) => {
      if (!done) return;
      askedFrom(from);
      focusInto(now.current.focus);
    });
  };

  const pickTarget = (target: SnapTarget) => {
    setPicking(false);
    const from = now.current.layout;
    void arrange((before) => placed(before, target.layout, target.zone, before.focus, filled)).then(
      (done) => {
        if (!done) return;
        askedFrom(from);
        focusInto(now.current.focus);
      },
    );
  };

  const closePane = (index: number) => {
    void (async () => {
      const pane = paneNow(index);
      // The note alone: closed as "back to the list" does, the pane stays for the next one.
      if (now.current.layout === "single") {
        const mine = pane.begin(null);
        // Another note opened meanwhile keeps the pane.
        if ((await side.leaveAll([pane], true)) && mine === pane.generation.current)
          emptyPane(pane);
        return;
      }
      if (await arrange((before) => closed(before, index, filled))) focusInto(now.current.focus);
    })();
  };

  const toggleLarge = (index = now.current.focus) => {
    // The window shows one note already: there is nothing to enlarge.
    if (aloneRef.current) return;
    put(largeToggled(now.current, index));
    focusInto(index);
  };

  const stepFocus = (step: 1 | -1) => {
    const next = focusStepped(now.current, step);
    focusPane(next.focus);
    focusInto(next.focus);
  };

  const drop = (ref: NoteRef, target: SnapTarget) => {
    const from = now.current.layout;
    void openNote(ref, true, true, false, target).then(() => {
      askedFrom(from);
    });
  };

  /**
   * A pane dragged by its head: the notes change places as they are, so neither the list nor the
   * disk has a say in it, and a new note without a file moves like every other.
   */
  const movePane = (index: number, target: SnapTarget) => {
    // Closed or emptied by something else while it was dragged.
    if (!now.current.slots.includes(index) || !filled(index)) return;
    const from = now.current.layout;
    void arrange((before) => placed(before, target.layout, target.zone, index, filled)).then(
      (done) => {
        if (!done) return;
        askedFrom(from);
        focusInto(now.current.focus);
      },
    );
  };

  /** Into an empty pane, else into a layout with room for it; a note open already gets the focus. */
  const openBeside = (ref: NoteRef) => {
    const there = paneWith(ref);
    if (there !== null) void openNote(ref, true);
    else drop(ref, besideTarget(now.current, taken));
  };

  /**
   * Where a dragged note would land is read against this (paneAim.ts): a pane by its head
   * (`pane`), or a row of the list, which may show in a pane already.
   */
  const shown = ({ pane, ref }: { pane: number | null; ref: NoteRef | null }): PanesShown => {
    const { layout, focus, large } = now.current;
    const own = pane ?? (ref === null ? null : (paneWith(ref)?.index ?? null));
    // A note made large covers the others: its head moves over itself alone.
    const covers = aloneRef.current || (large && pane !== null);
    return {
      layout,
      alone: covers && layout !== "single" ? zoneOf(now.current, focus) : null,
      own: own === null ? null : zoneOf(now.current, own),
      head: pane,
      ratios: side.ratios,
    };
  };

  /** The zone of a note in the list while it shows beside others, `null` for every other row. */
  const placementOf = (ref: NoteRef): PanePlacement | null => {
    if (!offered || arrangement.layout === "single") return null;
    const pane = panes.find(
      ({ note }) => note?.id === ref.id && note.folder.path === ref.folder.path,
    );
    const zone = pane === undefined ? null : zoneOf(arrangement, pane.index);
    return zone === null ? null : { layout: arrangement.layout, zone, ratios: layoutRatios };
  };

  const usable = offered && several && view === "browse";
  const act = useRef<(key: "next" | "previous" | "large") => void>(() => undefined);
  useEffect(() => {
    act.current = (key) => {
      if (key === "large") toggleLarge();
      else stepFocus(key === "next" ? 1 : -1);
    };
  });
  useEffect(() => {
    if (!usable) return;
    const onKey = (event: KeyboardEvent) => {
      const key = matchPaneShortcut(event, PLATFORM);
      if (key === null || endsComposition(event)) return;
      if (document.querySelector("dialog[open], .menu-panel, .popup-menu") !== null) return;
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) act.current(key);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [usable]);

  // Shared and locked notes open on their own pages. Said once, calmly, so nobody looks for the
  // notes that stood side by side; they are there again on the way back.
  const told = useRef(false);
  const away = offered && several && (view === "shared" || view === "locked");
  useEffect(() => {
    if (!away || told.current) return;
    told.current = true;
    inform({ message: t("panes.alone") });
  }, [away, inform, t]);

  const sayNoRoom = useCallback(() => {
    inform({ message: t("panes.noRoom") });
  }, [inform, t]);

  return {
    offered,
    setOffered,
    picking: picking && offered,
    setPicking,
    arrangement,
    panes,
    focused: focused.index,
    several,
    ratios: side.ratios,
    layoutRatios,
    /** Only the focused pane is in sight, because the window has no room for the others. */
    alone,
    setAlone: side.setAlone,
    changeRatios: side.changeRatios,
    resetRatios: side.resetRatios,
    focusPane,
    chooseLayout,
    pickTarget,
    closePane,
    toggleLarge,
    stepFocus,
    openBeside,
    drop,
    movePane,
    shown,
    placementOf,
    asked,
    sayNoRoom,
  };
}
