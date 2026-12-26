// The keys of the search in a note (shortcuts.ts), for every window that shows one. They count in
// the note alone: its text, its search bar, its header or its chat, or with the focus nowhere.
// Anywhere else (the list, its search field, the settings, a dialog) they stay without effect.

import { useEffect, type RefObject } from "react";

import type { NoteEditor } from "./editor";
import { editorSections, type NoteSections, type OutlineStore } from "./outline";
import { currentPlatform, matchFindShortcut, type FindAction } from "./shortcuts";

const PLATFORM = currentPlatform();

/** What holds one note: the page of the notes area or a sticky note's window. */
const NOTE = ".note-pane, .note";

/** Whether a key typed at `target` is meant for the note `host` belongs to. */
export function inNote(host: Element | null, target: EventTarget | null): boolean {
  const note = host?.closest(NOTE);
  if (host == null || note == null || !host.isConnected) return false;
  // Rolled up, a sticky note shows no text; behind a dialog, the note is not what one looks at.
  if (note.classList.contains("rolled")) return false;
  if (document.querySelector("dialog[open]") !== null) return false;
  return target === document.body || (target instanceof Node && note.contains(target));
}

/** Runs the search for a key of its own; `false` when the key is none, or none for this note. */
export function takeFindKey(
  event: KeyboardEvent,
  host: Element | null,
  editor: NoteEditor | null,
): boolean {
  const action = matchFindShortcut(event, PLATFORM);
  if (action === null || editor === null || !inNote(host, event.target)) return false;
  if (host?.closest("[hidden]") != null) return false;
  event.preventDefault();
  event.stopPropagation();
  editor.find(action);
  return true;
}

/** The keys for an editor without a window or page that listens for it. */
export function useFindKeys(
  host: RefObject<Element | null>,
  editor: RefObject<NoteEditor | null>,
): void {
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      takeFindKey(event, host.current, editor.current);
    };
    // The capture phase, as every key of a note: before the editor and what stands around it.
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [host, editor]);
}

/**
 * The note a page of its own shows (shared, locked), for the app menu and the command search: its
 * search and its sections.
 */
export interface PageFind {
  run: (action: FindAction) => void;
  /** Whether replacing is offered, too. */
  writable: boolean;
  /** Its headings and folding (ADR 0063). */
  sections: NoteSections;
}

/** Offers the search of a page's note to the app menu while `shown`. */
export function usePageFind(
  offer: (find: PageFind | null) => void,
  editor: RefObject<NoteEditor | null>,
  { shown, writable, outline }: { shown: boolean; writable: boolean; outline: OutlineStore },
): void {
  useEffect(() => {
    if (!shown) return;
    offer({
      run: (action) => editor.current?.find(action),
      writable,
      sections: editorSections(outline),
    });
    return () => {
      offer(null);
    };
  }, [offer, editor, shown, writable, outline]);
}
