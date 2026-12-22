// Scaling down a pasted image that is over the backend's limits (ADR 0038), before it is stored.
// The limits themselves stay in the backend, which checks every image again (images.rs).
//
// The size in pixels is read from the head of the file, so an image that would fill the memory is
// refused before anything is decoded. An image within the limits is never touched: its bytes are
// stored as they were copied. One that moves (GIF, animated WebP or PNG) would lose all but its
// first picture, so it is refused instead of scaled down.

/** The backend's limits per image (images.rs). */
export const MAX_IMAGE_BYTES = 10 * 1024 * 1024;
export const MAX_IMAGE_SIDE = 16_384;
export const MAX_IMAGE_PIXELS = 50_000_000;

/**
 * What is scaled down at most. Decoded, a pixel takes four bytes: 120 megapixels are 480 MB for a
 * moment, and the canvas and the browser's own work come on top. That is enough for the 108
 * megapixels of a phone's camera. A JPEG side has 65535 at most.
 */
export const MAX_SOURCE_BYTES = 100 * 1024 * 1024;
export const MAX_SOURCE_PIXELS = 120_000_000;
export const MAX_SOURCE_SIDE = 65_535;

/** How much of a file is read for its size: a photo's metadata may stand before it. */
export const HEAD_BYTES = 4 * 1024 * 1024;

/** The longest side a WebP can have is one less than the backend takes. */
const TARGET_SIDE = 16_383;
const MAX_ROUNDS = 8;
const QUALITY = 0.9;

// ---- The head of a file ------------------------------------------------------------------------

export interface ImageHead {
  kind: "png" | "jpeg" | "webp" | "gif";
  width: number;
  height: number;
  /** Several pictures one after another. */
  moves: boolean;
}

function ascii(data: DataView, at: number, length: number): string {
  if (at + length > data.byteLength) return "";
  let text = "";
  for (let i = 0; i < length; i++) text += String.fromCharCode(data.getUint8(at + i));
  return text;
}

function pngHead(data: DataView): ImageHead | null {
  if (data.byteLength < 24 || ascii(data, 12, 4) !== "IHDR") return null;
  // "acTL" makes an animated PNG and always stands before the picture's data. Where that data is not
  // reached in what was read, one may still come: then it counts as moving and is not scaled down.
  let moves = false;
  let reached = false;
  for (let at = 8; at + 8 <= data.byteLength; at += 12 + data.getUint32(at)) {
    const chunk = ascii(data, at + 4, 4);
    if (chunk === "IDAT") {
      reached = true;
      break;
    }
    if (chunk === "acTL") moves = true;
  }
  const [width, height] = [data.getUint32(16), data.getUint32(20)];
  return { kind: "png", width, height, moves: moves || !reached };
}

/** From segment to segment up to the first frame header, as the backend does. */
function jpegHead(data: DataView): ImageHead | null {
  let at = 2;
  while (at + 9 <= data.byteLength) {
    if (data.getUint8(at) !== 0xff) return null;
    const marker = data.getUint8(at + 1);
    if (marker === 0xff) {
      at += 1;
    } else if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd7)) {
      at += 2;
    } else if (marker === 0 || (marker >= 0xd8 && marker <= 0xda)) {
      return null;
    } else if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker)) {
      const [height, width] = [data.getUint16(at + 5), data.getUint16(at + 7)];
      return { kind: "jpeg", width, height, moves: false };
    } else {
      const length = data.getUint16(at + 2);
      if (length < 2) return null;
      at += 2 + length;
    }
  }
  return null;
}

function webpHead(data: DataView): ImageHead | null {
  if (data.byteLength < 30) return null;
  const uint24 = (at: number) => data.getUint16(at, true) + data.getUint8(at + 2) * 0x10000;
  const size = (width: number, height: number, moves = false): ImageHead => ({
    kind: "webp",
    width,
    height,
    moves,
  });
  switch (ascii(data, 12, 4)) {
    case "VP8X":
      return size(uint24(24) + 1, uint24(27) + 1, (data.getUint8(20) & 2) !== 0);
    case "VP8L": {
      const bits = data.getUint32(21, true);
      return size((bits & 0x3fff) + 1, ((bits >>> 14) & 0x3fff) + 1);
    }
    case "VP8 ":
      return size(data.getUint16(26, true) & 0x3fff, data.getUint16(28, true) & 0x3fff);
    default:
      return null;
  }
}

/** What the first bytes of a file say about it; `null` for no image a note takes. */
export function readImageHead(bytes: ArrayBuffer): ImageHead | null {
  const data = new DataView(bytes);
  let head: ImageHead | null = null;
  if (ascii(data, 0, 8) === "\x89PNG\r\n\x1a\n") head = pngHead(data);
  else if (ascii(data, 0, 3) === "\xff\xd8\xff") head = jpegHead(data);
  else if (ascii(data, 0, 4) === "RIFF" && ascii(data, 8, 4) === "WEBP") head = webpHead(data);
  else if (ascii(data, 0, 4) === "GIF8" && data.byteLength >= 10) {
    const [width, height] = [data.getUint16(6, true), data.getUint16(8, true)];
    head = { kind: "gif", width, height, moves: true };
  }
  return head !== null && head.width > 0 && head.height > 0 ? head : null;
}

// ---- What to do with it ------------------------------------------------------------------------

/** `keep`: store the bytes as they are; the backend has the last word on them. */
export type ImagePlan = "keep" | "shrink" | "refuse";

export function planImage(bytes: number, head: ImageHead | null): ImagePlan {
  if (head === null) return bytes <= MAX_IMAGE_BYTES ? "keep" : "refuse";
  const side = Math.max(head.width, head.height);
  const pixels = head.width * head.height;
  if (bytes <= MAX_IMAGE_BYTES && side <= MAX_IMAGE_SIDE && pixels <= MAX_IMAGE_PIXELS) {
    return "keep";
  }
  const manageable =
    bytes <= MAX_SOURCE_BYTES && side <= MAX_SOURCE_SIDE && pixels <= MAX_SOURCE_PIXELS;
  return manageable && !head.moves ? "shrink" : "refuse";
}

/** The largest scale, 1 at most, at which an image is within the limits of side and pixels. */
export function fitScale(width: number, height: number): number {
  return Math.min(
    1,
    TARGET_SIDE / Math.max(width, height),
    Math.sqrt(MAX_IMAGE_PIXELS / (width * height)),
  );
}

export type TargetType = "image/png" | "image/jpeg" | "image/webp";

/** A decoded image, drawn and encoded by the browser. */
export interface Picture {
  width: number;
  height: number;
  /** Whether anything shows through it. */
  transparent: () => boolean;
  /** `null` when the browser cannot write it. */
  encode: (
    width: number,
    height: number,
    type: TargetType,
    quality: number,
  ) => Promise<Blob | null>;
  close: () => void;
}

/**
 * The picture small enough to be stored, `null` when it does not get there. PNG first, which loses
 * nothing but pixels; where that is too large, JPEG, or WebP for a transparent one. A photo that
 * came as JPEG stays one. Then smaller and smaller, each step guided by the size of the last.
 */
export async function shrinkPicture(
  picture: Picture,
  kind: ImageHead["kind"],
): Promise<Blob | null> {
  const { width, height } = picture;
  const lossy: TargetType = kind !== "jpeg" && picture.transparent() ? "image/webp" : "image/jpeg";
  let scale = fitScale(width, height);
  const draw = (type: TargetType) =>
    picture.encode(
      Math.max(1, Math.floor(width * scale)),
      Math.max(1, Math.floor(height * scale)),
      type,
      QUALITY,
    );
  if (kind !== "jpeg") {
    const exact = await draw("image/png");
    if (exact !== null && exact.size <= MAX_IMAGE_BYTES) return exact;
  }
  for (let round = 0; round < MAX_ROUNDS; round++) {
    const blob = await draw(lossy);
    if (blob === null) return null;
    if (blob.size <= MAX_IMAGE_BYTES) return blob;
    scale *= Math.min(0.9, Math.max(0.5, 0.95 * Math.sqrt(MAX_IMAGE_BYTES / blob.size)));
  }
  return null;
}

let lastWork: Promise<unknown> = Promise.resolve();

/** Runs `work` once all before it is over: several large images at once would fill the memory. */
function oneAtATime<T>(work: () => Promise<T>): Promise<T> {
  const run = lastWork.then(work);
  lastWork = run.catch(() => undefined);
  return run;
}

export type FittedImage = { blob: Blob; shrunk: boolean } | null;

/** The image `file` as it can be stored, `null` when it is too large even for that. */
export async function fitImage(
  file: Blob,
  open: (file: Blob) => Promise<Picture> = openPicture,
): Promise<FittedImage> {
  // A huge file is not even looked into.
  if (file.size > MAX_SOURCE_BYTES) return null;
  const head = readImageHead(await file.slice(0, HEAD_BYTES).arrayBuffer());
  const plan = planImage(file.size, head);
  if (plan === "keep") return { blob: file, shrunk: false };
  if (plan === "refuse" || head === null) return null;
  // Every paste is an event of its own: a held Ctrl+V would decode them all side by side.
  return oneAtATime(() => shrinkFile(file, head.kind, open));
}

async function shrinkFile(
  file: Blob,
  kind: ImageHead["kind"],
  open: (file: Blob) => Promise<Picture>,
): Promise<FittedImage> {
  let picture: Picture | null = null;
  try {
    picture = await open(file);
    const blob = await shrinkPicture(picture, kind);
    return blob === null ? null : { blob, shrunk: true };
  } catch {
    // Damaged, or more than the browser can hold.
    return null;
  } finally {
    picture?.close();
  }
}

// ---- The browser's part ------------------------------------------------------------------------

/** The side of the small copy that is asked for transparency. */
const PROBE_SIDE = 512;

function drawn(
  bitmap: ImageBitmap,
  width: number,
  height: number,
  ground: string | null,
): { canvas: HTMLCanvasElement; context: CanvasRenderingContext2D } {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (context === null) throw new Error("No canvas for an image of this size");
  if (ground !== null) {
    context.fillStyle = ground;
    context.fillRect(0, 0, width, height);
  }
  context.imageSmoothingQuality = "high";
  context.drawImage(bitmap, 0, 0, width, height);
  return { canvas, context };
}

/** Decodes `file`, turned as its camera noted. */
async function openPicture(file: Blob): Promise<Picture> {
  const bitmap = await createImageBitmap(file);
  return {
    width: bitmap.width,
    height: bitmap.height,
    transparent: () => {
      const scale = Math.min(1, PROBE_SIDE / Math.max(bitmap.width, bitmap.height));
      const width = Math.max(1, Math.round(bitmap.width * scale));
      const height = Math.max(1, Math.round(bitmap.height * scale));
      const { data } = drawn(bitmap, width, height, null).context.getImageData(0, 0, width, height);
      for (let at = 3; at < data.length; at += 4) if (data[at] !== 255) return true;
      return false;
    },
    encode: async (width, height, type, quality) => {
      // JPEG has no transparency; without a ground it would turn black.
      const { canvas } = drawn(bitmap, width, height, type === "image/jpeg" ? "#ffffff" : null);
      const blob = await new Promise<Blob | null>((resolve) => {
        canvas.toBlob(resolve, type, quality);
      });
      // Gives the pixels back now, not when the canvas is collected.
      canvas.width = 0;
      canvas.height = 0;
      // A browser that cannot write a type writes PNG instead.
      return blob?.type === type ? blob : null;
    },
    close: () => {
      bitmap.close();
    },
  };
}
