// The text in an image of the editor (ADR 0051): two buttons at the image copy it or put it below
// the image's line. It is recognized on this computer when asked for; the note changes only by
// the second button, as one undo step.

import { isolateHistory } from "@codemirror/commands";
import type { Text } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";

import type { ImageTextAnswer } from "./api";
import type { LinkPlace } from "./editorImageSize";

/** What a button may say in the window's line about images. */
export type ImageTextNotice =
  | "imageText.copied"
  | "imageText.copyFailed"
  | "imageText.none"
  | "imageText.noLanguage"
  | "imageText.failed"
  | "imageText.moved";

export interface ImageTextRead {
  words: { copy: string; insert: string };
  /** `false` where no text can be recognized at all: no buttons. */
  offered: Promise<boolean>;
  read: (path: string) => Promise<ImageTextAnswer>;
  copy: (text: string) => Promise<boolean>;
  notify: (notice: ImageTextNotice) => void;
}

export interface EditorImageText {
  /** Bound to the note being loaded, asked at each load. */
  bind: () => ImageTextRead;
}

const BAR = "cm-image-text";

/**
 * `text` as Markdown that reads as exactly these characters: an image is someone else's content
 * and must not turn into headings, tasks, links or markup.
 */
export function asPlainMarkdown(text: string): string {
  return text
    .split("\n")
    .map((line) =>
      line
        .replace(/[\\`*[\]<|~]/g, "\\$&")
        // Inside a word an underscore means nothing.
        .replace(/(?<![\p{L}\p{N}])_|_(?![\p{L}\p{N}])/gu, "\\_")
        .replace(/&(?=#?[\p{L}\p{N}]+;)/gu, "\\&")
        .replace(/^([#>+=-])/, "\\$1")
        .replace(/^(\d{1,9})([.)])/, "$1\\$2"),
    )
    .join("\n");
}

const TABLE_RULE = /^\s*\|?(\s*:?-+:?\s*\|)+(\s*:?-+:?)?\s*$/;

/**
 * Where text goes below the image at `at`: after its line, or after the whole table that holds
 * it, with a blank line so it does not become a row.
 */
function below(doc: Text, at: number): { from: number; before: string } {
  const line = doc.lineAt(at);
  const filled = (n: number) => doc.line(n).text.trim() !== "";
  let first = line.number;
  while (first > 1 && filled(first - 1)) first -= 1;
  let last = line.number;
  while (last < doc.lines && filled(last + 1)) last += 1;
  for (let n = first + 1; n <= last; n += 1) {
    // The table begins with the header above its rule.
    if (TABLE_RULE.test(doc.line(n).text) && line.number >= n - 1) {
      return { from: doc.line(last).to, before: "\n\n" };
    }
  }
  return { from: line.to, before: "\n" };
}

function button(slot: HTMLElement, kind: string, label: string, act: () => Promise<void>) {
  const element = slot.ownerDocument.createElement("button");
  element.type = "button";
  element.dataset.imageText = kind;
  element.textContent = label;
  // Neither the cursor nor the focus moves with a press.
  element.addEventListener("mousedown", (event) => {
    event.preventDefault();
  });
  element.addEventListener("click", () => {
    if (element.getAttribute("aria-busy") === "true") return;
    element.setAttribute("aria-busy", "true");
    void act().finally(() => {
      element.removeAttribute("aria-busy");
    });
  });
  return element;
}

async function textOf(text: ImageTextRead, path: string): Promise<string | null> {
  let answer: ImageTextAnswer;
  try {
    answer = await text.read(path);
  } catch {
    answer = { status: "failed" };
  }
  if (answer.status === "text") return answer.text;
  text.notify(`imageText.${answer.status}`);
  return null;
}

/**
 * Gives the image in `slot` its text buttons; `writable` adds the one that puts the text into the
 * note, below the line `placeOf` names.
 */
export function imageTextButtons(
  view: EditorView,
  slot: HTMLElement,
  path: string,
  writable: boolean,
  text: ImageTextRead,
  placeOf: () => LinkPlace | null,
): void {
  void text.offered.then((offered) => {
    if (!offered || slot.querySelector("img") === null) return;
    slot.querySelector(`.${BAR}`)?.remove();
    const bar = slot.ownerDocument.createElement("span");
    bar.className = BAR;
    bar.append(
      button(slot, "copy", text.words.copy, async () => {
        const found = await textOf(text, path);
        if (found === null) return;
        const copied = await text.copy(found).catch(() => false);
        text.notify(copied ? "imageText.copied" : "imageText.copyFailed");
      }),
    );
    if (writable) {
      bar.append(
        button(slot, "insert", text.words.insert, async () => {
          const found = await textOf(text, path);
          if (found === null) return;
          // Another note or a lock may have come while the image was read.
          const link = slot.isConnected && !view.state.readOnly ? placeOf() : null;
          if (link === null) {
            text.notify("imageText.moved");
            return;
          }
          const place = below(view.state.doc, link.to);
          view.dispatch({
            changes: { from: place.from, insert: place.before + asPlainMarkdown(found) },
            annotations: isolateHistory.of("full"),
            userEvent: "input.paste",
          });
        }),
      );
    }
    slot.append(bar);
  });
}
