// Draws an image of a note (ADR 0038, noteImages.ts) the same way in the editor, the preview and on
// paper: into a slot element, as wide as the text at most and of limited height (styles.css,
// `.note-image`), or as one calm line when it cannot be shown. The address is set as a property of
// an <img>, never written into markup.

import { isImagePath, type ImageSize, type ImageSource } from "./noteImages";

/** The words an image needs in the UI language. */
export interface ImageWords {
  /** The name of an image without an alternative text: "Image". */
  image: string;
  /** What stands in place of an image that cannot be shown. */
  unavailable: string;
}

/** The attributes of a slot in rendered Markdown (markdownPreview.ts). */
export const IMAGE_SLOT = "data-note-image";
export const IMAGE_SLOT_ALT = "data-alt";
export const IMAGE_SLOT_WIDTH = "data-width";

/** Gives the image in `slot` the width the person chose, `null` for the automatic size. */
export function setChosenWidth(slot: HTMLElement, width: number | null): void {
  slot.classList.toggle("note-image-sized", width !== null);
  if (width === null) slot.style.removeProperty("--image-chosen");
  else slot.style.setProperty("--image-chosen", `${String(width)}px`);
}

/** The size as custom properties, so the image's place is kept before it is decoded. */
function reserve(slot: HTMLElement, size: ImageSize): void {
  slot.style.setProperty("--image-width", `${String(size.width)}px`);
  slot.style.setProperty("--image-ratio", String(size.width / size.height));
}

/**
 * Fills `slot` with the image at `path`. Resolves once it stands there or the line in its place
 * does; `changed` is called whenever the slot's height may have changed. `alt` is the image's name,
 * without a width (setChosenWidth).
 */
export function drawImage(
  slot: HTMLElement,
  path: string,
  alt: string,
  source: ImageSource,
  words: ImageWords,
  changed: () => void = () => undefined,
): Promise<void> {
  slot.classList.add("note-image");
  const unavailable = () => {
    const line = slot.ownerDocument.createElement("span");
    line.className = "note-image-missing";
    line.textContent =
      alt.trim() === "" ? words.unavailable : `${words.unavailable}: ${alt.trim()}`;
    slot.replaceChildren(line);
    changed();
  };
  const show = (url: string): Promise<void> =>
    new Promise((resolve) => {
      const img = slot.ownerDocument.createElement("img");
      img.alt = alt.trim() === "" ? words.image : alt.trim();
      img.draggable = false;
      // In step with the page, so an image drawn anew does not blink.
      img.decoding = "sync";
      const size = source.size(path);
      if (size !== null) reserve(slot, size);
      img.addEventListener("load", () => {
        const natural = { width: img.naturalWidth, height: img.naturalHeight };
        if (natural.width > 0 && natural.height > 0) {
          source.measured(path, natural);
          reserve(slot, natural);
        }
        changed();
        resolve();
      });
      img.addEventListener("error", () => {
        unavailable();
        resolve();
      });
      img.src = url;
      slot.replaceChildren(img);
    });
  const known = source.known(path);
  if (typeof known === "string") return show(known);
  // Known to be unavailable: the line stands at once, while the file is looked for again.
  if (known === null) unavailable();
  else slot.replaceChildren();
  return source.load(path).then((url) => {
    if (url !== null) return show(url);
    if (known !== null) unavailable();
    return undefined;
  });
}

/** Draws every image slot of rendered Markdown in `root`; resolves once all of them stand. */
export function fillImages(root: ParentNode, source: ImageSource, words: ImageWords) {
  const drawn: Promise<void>[] = [];
  for (const slot of root.querySelectorAll<HTMLElement>(`[${IMAGE_SLOT}]`)) {
    const path = slot.getAttribute(IMAGE_SLOT);
    if (!isImagePath(path)) continue;
    const width = slot.getAttribute(IMAGE_SLOT_WIDTH);
    setChosenWidth(slot, width === null ? null : Number(width));
    drawn.push(drawImage(slot, path, slot.getAttribute(IMAGE_SLOT_ALT) ?? "", source, words));
  }
  return { count: drawn.length, done: Promise.all(drawn).then(() => undefined) };
}
