// The preview of a link `[[Title]]` (ADR 0069): once the pointer rests on it, or with
// Alt+Shift+Enter, a small box shows the start of the note without opening it. One box for the
// window, found by the links' `data-note-link`, so the editor and the preview need no code of
// their own. It only reads; what a link names and how a note reads come from the caller.

import "./linkPreview.css";

import { checklistProgress } from "./noteText";
import { endsComposition, matchPreviewLinkShortcut } from "./shortcuts";

export const HOVER_DELAY_MS = 400;
export const LEAVE_DELAY_MS = 200;
const MAX_LINES = 12;
const MAX_CHARS = 800;
const GAP = 6;
/** The note's colors the box takes over from the link: it lies outside the note's element. */
const COLORS = ["--note-bg", "--note-text", "--note-muted", "--note-accent"] as const;

export interface LinkPreviewContent {
  title: string;
  text: string;
}

export interface LinkPreviewSource {
  /** The note `title` names from where `link` stands, `null` when there is none. */
  read: (title: string, link: HTMLElement) => Promise<LinkPreviewContent | null>;
  /** The app's quiet Markdown preview: no HTML of the note's, nothing loaded. */
  render: (markdown: string) => Promise<string>;
  words: {
    label: (title: string) => string;
    missing: string;
    failed: string;
    empty: string;
    progress: (done: number, total: number) => string;
  };
}

/** The first lines of a note without the line that only repeats its title. */
export function excerptOf(title: string, text: string): string {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const skipBlank = () => {
    while (lines.length > 0 && lines[0]?.trim() === "") lines.shift();
  };
  skipBlank();
  if (lines[0]?.replace(/^#+\s*/, "").trim() === title.trim()) lines.shift();
  skipBlank();
  return Array.from(lines.slice(0, MAX_LINES).join("\n")).slice(0, MAX_CHARS).join("");
}

const linkOf = (target: EventTarget | null): HTMLElement | null =>
  target instanceof Element ? target.closest<HTMLElement>("[data-note-link]") : null;

/** Puts the preview into the window; answers how to take it out again. */
export function installLinkPreview(source: LinkPreviewSource): () => void {
  const box = document.createElement("div");
  box.className = "link-preview";
  box.setAttribute("role", "tooltip");
  box.hidden = true;
  // Said aloud when it was asked for with the keys: the focus stays in the text.
  const said = document.createElement("div");
  said.className = "sr-only";
  said.setAttribute("role", "status");
  document.body.append(box, said);

  /** The link the box belongs to or is about to. */
  let anchor: HTMLElement | null = null;
  let tooltip: string | null = null;
  /** Counts the requests: only the newest one's answer is shown. */
  let asked = 0;
  let opening: number | null = null;
  let leaving: number | null = null;

  const stop = (timer: number | null) => {
    if (timer !== null) window.clearTimeout(timer);
  };

  const close = () => {
    stop(opening);
    stop(leaving);
    opening = leaving = null;
    asked += 1;
    box.hidden = true;
    box.replaceChildren();
    said.textContent = "";
    if (anchor !== null && tooltip !== null) anchor.setAttribute("title", tooltip);
    anchor = null;
    tooltip = null;
  };

  const place = (at: DOMRect) => {
    box.style.maxHeight = "";
    const height = box.offsetHeight;
    const width = box.offsetWidth;
    const below = window.innerHeight - at.bottom - 2 * GAP;
    const above = at.top - 2 * GAP;
    const under = height <= below || below >= above;
    const room = Math.max(under ? below : above, 0);
    box.style.maxHeight = `${String(room)}px`;
    box.style.top = `${String(under ? at.bottom + GAP : at.top - GAP - Math.min(height, room))}px`;
    box.style.left = `${String(Math.max(GAP, Math.min(at.left, window.innerWidth - width - GAP)))}px`;
  };

  const line = (className: string, text: string) => {
    const element = document.createElement("p");
    element.className = className;
    element.textContent = text;
    return element;
  };

  const show = async (link: HTMLElement, byKeys: boolean) => {
    const title = link.dataset["noteLink"] ?? "";
    const request = ++asked;
    const heading = document.createElement("h2");
    heading.textContent = title;
    let parts: HTMLElement[];
    try {
      const found = await source.read(title, link);
      if (request !== asked) return;
      if (found === null) {
        parts = [heading, line("link-preview-note", source.words.missing)];
      } else {
        heading.textContent = found.title;
        const excerpt = excerptOf(found.title, found.text);
        const { done, total } = checklistProgress(found.text);
        const body = document.createElement("div");
        body.className = "note-preview link-preview-body";
        // The renderer takes no HTML from a note and loads nothing (markdownPreview.ts).
        if (excerpt !== "") body.innerHTML = await source.render(excerpt);
        if (request !== asked) return;
        for (const control of body.querySelectorAll("a, button, input, [tabindex]")) {
          control.setAttribute("tabindex", "-1");
        }
        parts = [
          heading,
          excerpt === "" ? line("link-preview-note", source.words.empty) : body,
          ...(total > 0 ? [line("link-preview-progress", source.words.progress(done, total))] : []),
        ];
      }
    } catch {
      if (request !== asked) return;
      parts = [heading, line("link-preview-note", source.words.failed)];
    }
    if (!link.isConnected) {
      close();
      return;
    }
    const colors = window.getComputedStyle(link);
    for (const name of COLORS) box.style.setProperty(name, colors.getPropertyValue(name));
    box.setAttribute("aria-label", source.words.label(heading.textContent));
    box.replaceChildren(...parts);
    box.hidden = false;
    place(link.getBoundingClientRect());
    said.textContent = byKeys ? parts.map((part) => part.textContent).join(". ") : "";
  };

  const aim = (link: HTMLElement) => {
    close();
    anchor = link;
    tooltip = link.getAttribute("title");
    link.removeAttribute("title");
  };

  const onOver = (event: MouseEvent) => {
    if (event.target instanceof Node && box.contains(event.target)) {
      stop(leaving);
      leaving = null;
      return;
    }
    const link = linkOf(event.target);
    if (link === null) return;
    stop(leaving);
    leaving = null;
    if (link === anchor) return;
    aim(link);
    opening = window.setTimeout(() => {
      opening = null;
      void show(link, false);
    }, HOVER_DELAY_MS);
  };

  const onOut = (event: MouseEvent) => {
    if (anchor === null) return;
    const from = event.target instanceof Node ? event.target : null;
    const to = event.relatedTarget instanceof Node ? event.relatedTarget : null;
    if (from === null || !(anchor.contains(from) || box.contains(from))) return;
    if (to !== null && (anchor.contains(to) || box.contains(to))) return;
    // Not shown yet: passing over a link reads nothing.
    if (box.hidden) {
      close();
      return;
    }
    stop(leaving);
    leaving = window.setTimeout(close, LEAVE_DELAY_MS);
  };

  const onKey = (event: KeyboardEvent) => {
    if (endsComposition(event)) return;
    if (matchPreviewLinkShortcut(event)) {
      const focused = document.activeElement;
      // The link with the focus (preview), else the one the cursor stands in (editor).
      const link =
        linkOf(focused) ??
        focused?.closest(".cm-editor")?.querySelector<HTMLElement>(".cm-note-link-editing") ??
        null;
      if (link === null) return;
      event.preventDefault();
      event.stopPropagation();
      aim(link);
      void show(link, true);
      return;
    }
    if (anchor === null || ["Shift", "Control", "Alt", "Meta"].includes(event.key)) return;
    if (event.key === "Escape" && !box.hidden && !endsComposition(event)) {
      event.preventDefault();
      event.stopPropagation();
    }
    close();
  };

  const onPress = (event: Event) => {
    if (event.target instanceof Node && box.contains(event.target)) return;
    if (anchor !== null) close();
  };

  document.addEventListener("mouseover", onOver);
  document.addEventListener("mouseout", onOut);
  document.addEventListener("keydown", onKey, true);
  document.addEventListener("mousedown", onPress, true);
  document.addEventListener("scroll", onPress, true);
  window.addEventListener("blur", close);
  return () => {
    close();
    document.removeEventListener("mouseover", onOver);
    document.removeEventListener("mouseout", onOut);
    document.removeEventListener("keydown", onKey, true);
    document.removeEventListener("mousedown", onPress, true);
    document.removeEventListener("scroll", onPress, true);
    window.removeEventListener("blur", close);
    box.remove();
    said.remove();
  };
}
