// The card of an attached file (ADR 0065), the same in the editor, the preview and on paper: its
// name, type and size on one quiet button. A click opens the file or shows it in its folder; the
// backend decides which. The name shown is the one in the address, never the link's label, so a
// hand written label cannot disguise a file.

import type { Translate } from "./i18n";
import { lineIcon } from "./lineIcon";
import { fileNameOf, fileType, isFilePath, type FileInfo, type FileScope } from "./noteFiles";
import { formatBytes } from "./versions";

/** The words of a card in the UI language. */
export interface FileWords {
  /** The type of a file without an extension. */
  kind: string;
  unavailable: string;
  /** The button's accessible name, for a file that opens and for one only shown. */
  open: (name: string, type: string, size: string) => string;
  show: (name: string, type: string, size: string) => string;
  /** The language sizes are written in. */
  language: string;
}

export function fileWords(t: Translate, language: string): FileWords {
  return {
    kind: t("files.kind"),
    unavailable: t("files.unavailable"),
    open: (name, type, size) => t("files.open", { name, type, size }),
    show: (name, type, size) => t("files.show", { name, type, size }),
    language,
  };
}

/** The attributes of a slot in rendered Markdown (markdownPreview.ts). */
export const FILE_SLOT = "data-note-file";

const PAPERCLIP = [
  [
    "path",
    {
      d: "M13 7.5l-5.2 5.2a3 3 0 0 1-4.3-4.3l5.7-5.7a2 2 0 0 1 2.9 2.9L6.5 11.2a1 1 0 0 1-1.4-1.4l5-5",
    },
  ],
] as const;

export interface CardActions {
  /** What a click does; without it the card is only shown (paper). */
  open?: ((path: string) => void) | undefined;
}

function part(document: Document, className: string, text: string): HTMLSpanElement {
  const span = document.createElement("span");
  span.className = className;
  span.textContent = text;
  return span;
}

/**
 * Fills `slot` with the card of the file at `path`, at once with its name and type, then with its
 * size or with the word that it is not there. `changed` is called when the slot's height may have
 * changed.
 */
export function drawFileCard(
  slot: HTMLElement,
  path: string,
  source: FileScope | null,
  words: FileWords,
  actions: CardActions = {},
  changed: () => void = () => undefined,
): Promise<void> {
  const document = slot.ownerDocument;
  const name = fileNameOf(path) ?? path;
  const type = fileType(name) ?? words.kind;
  const card = document.createElement(actions.open === undefined ? "span" : "button");
  card.className = "note-file-card";
  if (card instanceof HTMLButtonElement) {
    card.type = "button";
    card.title = name;
    card.addEventListener("click", (event) => {
      event.preventDefault();
      actions.open?.(path);
    });
  }
  const icon = lineIcon(PAPERCLIP, 16);
  icon.classList.add("note-file-icon");
  const meta = part(document, "note-file-meta", type);
  card.append(icon, part(document, "note-file-name", name), meta);
  slot.replaceChildren(card);
  if (source === null) return Promise.resolve();
  const show = (info: FileInfo | null) => {
    if (info === null) {
      card.classList.add("note-file-missing");
      meta.textContent = words.unavailable;
      if (card instanceof HTMLButtonElement) card.disabled = true;
    } else {
      const size = formatBytes(info.size, words.language);
      meta.textContent = `${type} · ${size}`;
      card.setAttribute(
        "aria-label",
        (info.action === "open" ? words.open : words.show)(name, type, size),
      );
    }
    changed();
  };
  return source.info(path).then(show, () => {
    show(null);
  });
}

/** Draws every file slot of rendered Markdown in `root`; resolves once all of them stand. */
export function fillFiles(
  root: ParentNode,
  source: FileScope | null,
  words: FileWords,
  actions: CardActions = {},
): Promise<void> {
  const drawn: Promise<void>[] = [];
  for (const slot of root.querySelectorAll<HTMLElement>(`[${FILE_SLOT}]`)) {
    const path = slot.getAttribute(FILE_SLOT);
    if (isFilePath(path)) drawn.push(drawFileCard(slot, path, source, words, actions));
  }
  return Promise.all(drawn).then(() => undefined);
}
