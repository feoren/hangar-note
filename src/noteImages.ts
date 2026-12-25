// Images in private notes (ADR 0038): a note's text links a file beside it as
// `![](assets/<sha256>.<ext>)`, and the backend hands its bytes over as Base64. This module holds
// the rules and the memory: which address is an image of a note, what a paste brings, how an answer
// becomes something to show. Drawing is noteImageView.ts, the editor's part editorImages.ts.
//
// Only the exact form above is ever asked for; every other address stays its alternative text and
// nothing is loaded from the network. An image shows as a `data:` address, the only source the CSP
// allows beside the app's own files, and only with one of the four types below: never SVG.

import { imageName, splitWidth } from "./imageWidth";
import { fileLinks, fileNameOf } from "./noteFiles";

const MIME_BY_EXTENSION: Readonly<Record<string, string>> = {
  png: "image/png",
  jpg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
};
const IMAGE_MIMES: ReadonlySet<string> = new Set(Object.values(MIME_BY_EXTENSION));

const PATH = "assets\\/[0-9a-f]{64}\\.(?:png|jpg|gif|webp)";
const IMAGE_PATH = new RegExp(`^${PATH}$`);
// The alternative text without brackets: a run of "![" stays linear to read that way.
const IMAGE_LINK = new RegExp(`!\\[([^[\\]\\n]*)\\]\\((${PATH})\\)`, "g");

/** Whether `address` names an image of a note, in the only form that is ever loaded. */
export function isImagePath(address: unknown): address is string {
  // `$` alone would let a trailing line break through in other engines; the length settles it.
  return typeof address === "string" && address.length <= 80 && IMAGE_PATH.test(address);
}

/** An image link in a text: its place, its name, the width it was given and its address. */
export interface ImageLink {
  from: number;
  to: number;
  /** The alternative text without the width. */
  alt: string;
  /** `null`: the automatic size. */
  width: number | null;
  path: string;
}

/** Every link to an image of a note in `text`, in order. Code is not told apart here. */
export function imageLinks(text: string): ImageLink[] {
  // Most notes have none; one look for the fixed part answers that.
  if (!text.includes("](assets/")) return [];
  return Array.from(text.matchAll(IMAGE_LINK), (match) => {
    const { name, width } = splitWidth(match[1] ?? "");
    const to = match.index + match[0].length;
    return { from: match.index, to, alt: name, width, path: match[2] ?? "" };
  });
}

/** The Markdown of a pasted image. */
export function imageMarkdown(path: string): string {
  return `![](${path})`;
}

/**
 * `text` with each image link, and each link to an attached file, as its name: titles and
 * excerpts never show a hash or a width.
 */
export function withoutImageLinks(text: string): string {
  let shown = text.replace(IMAGE_LINK, (_link, alt: string) => imageName(alt));
  for (const link of fileLinks(shown).reverse()) {
    const label = shown.slice(link.from, link.to).replace(/^!?\[([^\]]*)\].*$/s, "$1");
    shown = shown.slice(0, link.from) + label + shown.slice(link.to);
  }
  return shown;
}

// Any mention of the exact form, but not as part of a longer path or word.
const ADDRESS = new RegExp(
  `(?<![\\p{Alphabetic}\\p{N}_\\-/\\\\.%])${PATH}(?![\\p{Alphabetic}\\p{N}_-])`,
  "gu",
);
/** The start of an image link that ends right before its address. */
const LINK_START = /!\[([^[\]\n]*)\]\($/;
/** The same for a link to an attached file (ADR 0065). */
const FILE_LINK_START = /!?\[([^[\]\n]*)\]\(<?$/;
const FILE_ADDRESS = new RegExp(
  `(?<![\\p{Alphabetic}\\p{N}_\\-/\\\\.%])files\\/[0-9a-f]{32}\\/[^\\s()<>"]+`,
  "gu",
);

/**
 * `text` as the backend hands out a card's preview, by the exact rule of its `without_images`
 * (images.rs, both tested with withoutImages.cases.json): an image link is its name (its
 * alternative text without the width), any other image address is gone. Unlike
 * [`withoutImageLinks`] this is for comparing a line of the file with the same line of a preview.
 */
export function withoutImages(text: string): string {
  let shown = "";
  let from = 0;
  const files = Array.from(text.matchAll(FILE_ADDRESS)).filter(
    (match) => fileNameOf(match[0]) !== null,
  );
  const images = Array.from(text.matchAll(ADDRESS));
  for (const match of [...images, ...files].sort((a, b) => a.index - b.index)) {
    const end = match.index + match[0].length;
    const before = text.slice(from, match.index);
    const image = !match[0].startsWith("files/");
    // The address of a file may stand in angle brackets.
    const angled = !image && before.endsWith("<") && text.startsWith(">)", end);
    const close = angled ? end + 1 : end;
    const link = text.startsWith(")", close)
      ? (image ? LINK_START : FILE_LINK_START).exec(before)
      : null;
    const name = link?.[1] ?? "";
    shown +=
      link === null ? before : before.slice(0, link.index) + (image ? imageName(name) : name);
    from = link === null ? end : close + 1;
  }
  return shown + text.slice(from);
}

/**
 * The same for an excerpt the backend cut (`…`), where the cut may go through a link: the rest of
 * a link at either end goes as well, and what is left of its width.
 */
export function withoutCutImageLinks(excerpt: string): string {
  return (
    withoutImageLinks(excerpt)
      .replace(
        new RegExp(`^…([^[\\]]*)\\]\\(${PATH}\\)`),
        // Digits alone are the end of a width more likely than a name.
        (_rest, alt: string) => `…${/^\d{1,4}$/.test(alt) ? "" : imageName(alt)}`,
      )
      .replace(/^…(?:(?:[^\s/]*\/)?[0-9a-f]{0,64}\.)?(?:png|jpg|gif|webp)\)/, "…")
      .replace(
        /!\[([^[\]]*)\]\((?:assets\/[0-9a-f]{0,64}(?:\.[a-z]{0,4})?|[a-z]{0,6})…$/,
        (_rest, alt: string) => `${imageName(alt)}…`,
      )
      .replace(/!\[([^[\]|]*)\\?\|\d{1,4}\]?…$/, "$1…")
      // A link to an attached file the cut went through.
      .replace(/!?\[([^[\]]*)\]\(files\/[^\s()]*…$/, "$1…")
      .replace(/^…[^\s()[\]]*\/[0-9a-f]{32}\/[^\s()]*\)/, "…")
  );
}

// ---- Pasting -----------------------------------------------------------------------------------

/** What a paste event offers, as far as this module reads it (`DataTransfer`). */
export interface PasteData {
  getData: (format: string) => string;
  files: ArrayLike<File>;
}

/**
 * The images of a paste, none when it carries text: Word, Excel and browsers put a picture of the
 * copied text beside the text, and the text is what the person means.
 */
export function pastedImages(data: PasteData | null): File[] {
  if (data === null) return [];
  const images = Array.from(data.files).filter((file) => file.type.startsWith("image/"));
  if (images.length === 0 || data.getData("text/plain").trim() !== "") return [];
  return images;
}

/** The bytes of `file` as standard Base64, read by the browser itself (fast for 10 MiB). */
export function fileBase64(file: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const url = typeof reader.result === "string" ? reader.result : "";
      resolve(url.slice(url.indexOf(",") + 1));
    };
    reader.onerror = () => {
      reject(reader.error ?? new Error("The pasted image could not be read"));
    };
    reader.readAsDataURL(file);
  });
}

// ---- Showing -----------------------------------------------------------------------------------

/** Standard Base64 and nothing else, so an answer can never end the address it is put into. */
const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/;

function dataUrl(mime: string, data: string): string | null {
  return IMAGE_MIMES.has(mime) && BASE64.test(data) ? `data:${mime};base64,${data}` : null;
}

/** The `data:` address of the backend's answer `{ mime, data }`, `null` for anything else. */
export function imageDataUrl(answer: unknown): string | null {
  if (typeof answer !== "object" || answer === null) return null;
  if (!("mime" in answer) || !("data" in answer)) return null;
  const { mime, data } = answer;
  return typeof mime === "string" && typeof data === "string" ? dataUrl(mime, data) : null;
}

export interface ImageSize {
  width: number;
  height: number;
}

/** Where the images of one scope come from. */
export interface ImageSource {
  /** What is known right now: the address, `null` for an unavailable image, else `undefined`. */
  known: (path: string) => string | null | undefined;
  /** The image's address, read when it is not held; `null` when it cannot be shown. */
  load: (path: string) => Promise<string | null>;
  /** The size it had when it was last shown, so its place is kept before it shows again. */
  size: (path: string) => ImageSize | null;
  measured: (path: string, size: ImageSize) => void;
}

/** The images of one scope, with the way to add one. */
export interface ImageScope extends ImageSource {
  /** Stores an image given as Base64; answers its address in the note's text. */
  add: (data: string) => Promise<string>;
}

/** The backend commands of a scope. */
export interface ImageCommands {
  read: (path: string) => Promise<unknown>;
  add: (data: string) => Promise<string>;
}

export interface ImageCache {
  /** The images of the scope `key`; the same object for the same key. */
  scope: (key: string, commands: ImageCommands) => ImageScope;
}

/** Characters of `data:` addresses a window holds: room for three images of the largest size. */
export const CACHE_CHARS = 48 * 1024 * 1024;
/** Sizes are two numbers each; the oldest go so that they never pile up. */
const MAX_SIZES = 1000;

/**
 * A window's memory of images, bounded over all scopes: the ones not used for longest go first.
 * An image that could not be shown is asked for again each time, as a sync may bring its file.
 */
export function createImageCache(maxChars = CACHE_CHARS): ImageCache {
  const urls = new Map<string, string>();
  const sizes = new Map<string, ImageSize>();
  const missing = new Set<string>();
  const running = new Map<string, Promise<string | null>>();
  const scopes = new Map<string, ImageScope>();
  let held = 0;

  const drop = (key: string) => {
    held -= urls.get(key)?.length ?? 0;
    urls.delete(key);
  };
  const hold = (key: string, url: string) => {
    missing.delete(key);
    drop(key);
    if (url.length > maxChars) return;
    urls.set(key, url);
    held += url.length;
    for (const oldest of urls.keys()) {
      if (held <= maxChars) break;
      drop(oldest);
    }
  };
  /** The held address, marked as used last. */
  const touch = (key: string): string | undefined => {
    const url = urls.get(key);
    if (url === undefined) return undefined;
    urls.delete(key);
    urls.set(key, url);
    return url;
  };

  const createScope = (scopeKey: string, commands: ImageCommands): ImageScope => {
    const keyOf = (path: string) => `${scopeKey}\n${path}`;
    const read = async (path: string): Promise<string | null> => {
      const key = keyOf(path);
      let url: string | null;
      try {
        url = imageDataUrl(await commands.read(path));
      } catch {
        // Gone, unreadable or not allowed: the note shows one calm line for all of them.
        url = null;
      }
      if (url === null) missing.add(key);
      else hold(key, url);
      return url;
    };
    return {
      known: (path) => touch(keyOf(path)) ?? (missing.has(keyOf(path)) ? null : undefined),
      load: (path) => {
        if (!isImagePath(path)) return Promise.resolve(null);
        const key = keyOf(path);
        const url = touch(key);
        if (url !== undefined) return Promise.resolve(url);
        const under = running.get(key);
        if (under !== undefined) return under;
        const work = read(path).finally(() => running.delete(key));
        running.set(key, work);
        return work;
      },
      size: (path) => sizes.get(keyOf(path)) ?? null,
      measured: (path, size) => {
        if (size.width <= 0 || size.height <= 0) return;
        const key = keyOf(path);
        sizes.delete(key);
        sizes.set(key, size);
        const oldest = sizes.keys().next().value;
        if (sizes.size > MAX_SIZES && oldest !== undefined) sizes.delete(oldest);
      },
      add: async (data) => {
        const path = await commands.add(data);
        if (!isImagePath(path)) throw new Error("add_note_image answered no image path");
        // Held right away: the image just pasted shows without asking for it back.
        const mime = MIME_BY_EXTENSION[path.slice(path.lastIndexOf(".") + 1)] ?? "";
        const url = dataUrl(mime, data);
        if (url !== null) hold(keyOf(path), url);
        return path;
      },
    };
  };

  return {
    scope: (key, commands) => {
      const existing = scopes.get(key);
      if (existing !== undefined) return existing;
      const made = createScope(key, commands);
      scopes.set(key, made);
      return made;
    },
  };
}
