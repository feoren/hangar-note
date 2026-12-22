// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import {
  fitImage,
  fitScale,
  MAX_IMAGE_BYTES,
  MAX_SOURCE_BYTES,
  planImage,
  readImageHead,
  shrinkPicture,
  type ImageHead,
  type Picture,
} from "./imageShrink";

const MIB = 1024 * 1024;
const be16 = (value: number) => [(value >> 8) & 255, value & 255];
const be32 = (value: number) => [...be16(value >>> 16), ...be16(value & 0xffff)];
const le24 = (value: number) => [value & 255, (value >> 8) & 255, (value >> 16) & 255];
const text = (value: string) => Array.from(value, (char) => char.charCodeAt(0));
const chunk = (name: string, data: number[]) => [
  ...be32(data.length),
  ...text(name),
  ...data,
  ...[0, 0, 0, 0],
];

// Heads of images only; nothing here is a whole picture.
const pngStart = (width: number, height: number, more: number[] = []) => [
  ...text("\x89PNG\r\n\x1a\n"),
  ...chunk("IHDR", [...be32(width), ...be32(height), 8, 6, 0, 0, 0]),
  ...more,
];
const png = (width: number, height: number, more: number[] = []) => [
  ...pngStart(width, height, more),
  ...chunk("IDAT", [1]),
];
const jpeg = (width: number, height: number, before: number[] = []) => [
  ...[0xff, 0xd8],
  ...before,
  ...[0xff, 0xc2, 0, 11, 8, ...be16(height), ...be16(width), 3, 0],
];
const webp = (name: string, data: number[]) => [
  ...text("RIFF"),
  ...[0, 0, 0, 0],
  ...text("WEBP"),
  ...text(name),
  ...[data.length, 0, 0, 0],
  ...data,
  ...Array<number>(16).fill(0),
];
const vp8x = (width: number, height: number, flags = 0) =>
  webp("VP8X", [flags, 0, 0, 0, ...le24(width - 1), ...le24(height - 1)]);
const gif = (width: number, height: number) => [
  ...text("GIF89a"),
  ...[width & 255, width >> 8, height & 255, height >> 8, 0, 0, 0],
];

const head = (bytes: number[]) => readImageHead(new Uint8Array(bytes).buffer);

describe("the head of an image", () => {
  it("tells format and size", () => {
    expect(head(png(20_000, 3))).toEqual({ kind: "png", width: 20_000, height: 3, moves: false });
    expect(head(jpeg(9000, 7000))).toEqual({
      kind: "jpeg",
      width: 9000,
      height: 7000,
      moves: false,
    });
    expect(head(vp8x(16_383, 70_000))).toMatchObject({ width: 16_383, height: 70_000 });
    // 300 x 200, lossless: 14 bits each, less one.
    const bits = 299 | (199 << 14);
    const lossless = [0x2f, bits & 255, (bits >> 8) & 255, (bits >> 16) & 255, bits >>> 24];
    expect(head(webp("VP8L", lossless))).toMatchObject({ width: 300, height: 200 });
    const lossy = [0, 0, 0, 0x9d, 1, 0x2a, 0x2c, 0x41, 200, 0];
    expect(head(webp("VP8 ", lossy))).toMatchObject({ width: 300, height: 200 });
    expect(head(gif(300, 200))).toEqual({ kind: "gif", width: 300, height: 200, moves: true });
  });

  it("is found behind a photo's metadata, not inside it", () => {
    const inside = jpeg(160, 120);
    const exif = [0xff, 0xe1, ...be16(inside.length + 2), ...inside];
    expect(head(jpeg(4000, 3000, [...exif, 0xff]))).toMatchObject({ width: 4000, height: 3000 });
  });

  it("tells what moves", () => {
    expect(head(png(9, 9, chunk("acTL", [0, 0, 0, 2, 0, 0, 0, 0])))?.moves).toBe(true);
    expect(head(png(9, 9, [...chunk("IDAT", [1]), ...chunk("acTL", [])]))?.moves).toBe(false);
    expect(head(vp8x(9, 9, 2))?.moves).toBe(true);
    // Metadata longer than what is read: whether it moves stays open, so it counts as moving.
    expect(head(pngStart(9, 9, chunk("tEXt", [1, 2])))?.moves).toBe(true);
  });

  it("is none for anything cut, damaged or of another format", () => {
    for (const whole of [png(20, 3), jpeg(20, 3), vp8x(20, 3).slice(0, 30), gif(20, 3)]) {
      for (let end = 0; end < whole.length; end++) {
        expect(() => head(whole.slice(0, end))).not.toThrow();
      }
      expect(head(whole.slice(0, 9))).toBeNull();
    }
    expect(head(png(0, 3))).toBeNull();
    expect(head(jpeg(20, 0))).toBeNull();
    expect(head(text("<svg></svg>"))).toBeNull();
    expect(head([0xff, 0xd8, 0xff, 0xe0, 0, 0, 1, 2, 3, 4, 5, 6])).toBeNull();
  });
});

describe("what happens to a pasted image", () => {
  const of = (width: number, height: number, more: Partial<ImageHead> = {}): ImageHead => ({
    kind: "png",
    width,
    height,
    moves: false,
    ...more,
  });

  it("is nothing within the backend's limits", () => {
    expect(planImage(MAX_IMAGE_BYTES, of(10_000, 5000))).toBe("keep");
    expect(planImage(10, of(16_384, 3000))).toBe("keep");
    expect(planImage(10, of(300, 200, { kind: "gif", moves: true }))).toBe("keep");
    // No image we know: the backend says so.
    expect(planImage(10, null)).toBe("keep");
  });

  it("is scaling down over any of them", () => {
    expect(planImage(MAX_IMAGE_BYTES + 1, of(100, 100))).toBe("shrink");
    expect(planImage(10, of(16_385, 100))).toBe("shrink");
    expect(planImage(10, of(10_000, 5001))).toBe("shrink");
    expect(planImage(MAX_SOURCE_BYTES, of(12_000, 10_000))).toBe("shrink");
  });

  it("is refusal where memory would run out or the movement would go", () => {
    expect(planImage(MAX_SOURCE_BYTES + 1, of(100, 100))).toBe("refuse");
    expect(planImage(10, of(12_001, 10_000))).toBe("refuse");
    expect(planImage(10, of(65_536, 10))).toBe("refuse");
    expect(planImage(MAX_IMAGE_BYTES + 1, null)).toBe("refuse");
    expect(planImage(MAX_IMAGE_BYTES + 1, of(9, 9, { moves: true }))).toBe("refuse");
  });
});

/** A picture whose files are `bytesPerPixel` large. */
function picture(
  width: number,
  height: number,
  bytesPerPixel: Partial<Record<string, number>>,
  transparent = false,
) {
  const encode = vi.fn((w: number, h: number, type: string) => {
    const rate = bytesPerPixel[type];
    if (rate === undefined) return Promise.resolve(null);
    const blob = new Blob(["x"], { type });
    Object.defineProperty(blob, "size", { value: Math.ceil(w * h * rate) });
    return Promise.resolve<Blob | null>(blob);
  });
  const close = vi.fn();
  const made: Picture = { width, height, transparent: () => transparent, encode, close };
  return { made, encode, close };
}

describe("scaling down", () => {
  it("keeps to sides and pixels, and never enlarges", () => {
    expect(fitScale(100, 100)).toBe(1);
    for (const [width, height] of [
      [60_000, 1200],
      [100, 65_000],
      [12_000, 10_000],
    ] as const) {
      const scale = fitScale(width, height);
      expect(Math.max(width, height) * scale).toBeLessThanOrEqual(16_383.001);
      expect(width * height * scale * scale).toBeLessThanOrEqual(50_000_001);
    }
  });

  it("writes PNG where that is small enough", async () => {
    const { made, encode } = picture(20_000, 1000, { "image/png": 0.1 });
    expect((await shrinkPicture(made, "png"))?.type).toBe("image/png");
    expect(encode).toHaveBeenCalledTimes(1);
    expect(encode.mock.calls[0]?.slice(0, 2)).toEqual([16_383, 819]);
  });

  it("goes on to JPEG, or to WebP for a transparent image", async () => {
    const rates = { "image/png": 3, "image/jpeg": 0.3, "image/webp": 0.2 };
    const opaque = picture(5000, 4000, rates);
    expect((await shrinkPicture(opaque.made, "png"))?.type).toBe("image/jpeg");
    const clear = picture(5000, 4000, rates, true);
    expect((await shrinkPicture(clear.made, "webp"))?.type).toBe("image/webp");
    expect(clear.encode.mock.lastCall?.slice(0, 2)).toEqual([5000, 4000]);
  });

  it("leaves a photo a JPEG", async () => {
    const { made, encode } = picture(9000, 6000, { "image/png": 0.1, "image/jpeg": 0.1 });
    expect((await shrinkPicture(made, "jpeg"))?.type).toBe("image/jpeg");
    expect(encode).toHaveBeenCalledTimes(1);
  });

  it("takes fewer pixels until the file fits", async () => {
    const { made, encode } = picture(7000, 7000, { "image/jpeg": 1 });
    const blob = await shrinkPicture(made, "jpeg");
    expect(blob?.size).toBeLessThanOrEqual(MAX_IMAGE_BYTES);
    // Not far below what would have fitted either.
    expect(blob?.size).toBeGreaterThan(MAX_IMAGE_BYTES * 0.7);
    expect(encode.mock.calls.length).toBeLessThan(4);
  });

  it("gives up in the end", async () => {
    expect(await shrinkPicture(picture(100, 100, { "image/jpeg": 1e9 }).made, "jpeg")).toBeNull();
    expect(await shrinkPicture(picture(100, 100, {}).made, "png")).toBeNull();
  });
});

describe("fitImage", () => {
  const file = (bytes: number[], size?: number) => {
    const made = new File([new Uint8Array(bytes)], "image");
    if (size !== undefined) Object.defineProperty(made, "size", { value: size });
    return made;
  };

  it("hands an image within the limits on as it is", async () => {
    const open = vi.fn();
    const small = file(png(300, 200));
    expect(await fitImage(small, open)).toEqual({ blob: small, shrunk: false });
    expect(open).not.toHaveBeenCalled();
  });

  it("scales a larger one down and lets go of it", async () => {
    const { made, close } = picture(20_000, 100, { "image/png": 1 });
    const fitted = await fitImage(file(png(20_000, 100)), () => Promise.resolve(made));
    expect(fitted?.shrunk).toBe(true);
    expect(fitted?.blob.type).toBe("image/png");
    expect(close).toHaveBeenCalledTimes(1);
  });

  it("refuses without decoding what is beyond the limits of a source", async () => {
    const open = vi.fn();
    expect(await fitImage(file(png(100, 100), 101 * MIB), open)).toBeNull();
    expect(await fitImage(file(png(60_000, 60_000)), open)).toBeNull();
    expect(await fitImage(file(gif(100, 100), 11 * MIB), open)).toBeNull();
    expect(open).not.toHaveBeenCalled();
  });

  it("decodes one image at a time, also over several pastes and after a damaged one", async () => {
    let opened = 0;
    let most = 0;
    const large = () => file(png(20_000, 100));
    const damaged = large();
    const open = async (source: Blob) => {
      opened += 1;
      most = Math.max(most, opened);
      await new Promise((resolve) => setTimeout(resolve, 1));
      if (source === damaged) {
        opened -= 1;
        throw new Error("damaged");
      }
      const { made } = picture(20_000, 100, { "image/png": 1 });
      return {
        ...made,
        close: () => {
          opened -= 1;
        },
      };
    };
    const files = [large(), damaged, large(), large()];
    const fitted = await Promise.all(files.map((each) => fitImage(each, open)));
    expect(fitted.map((each) => each?.shrunk ?? null)).toEqual([true, null, true, true]);
    expect(most).toBe(1);
    expect(opened).toBe(0);
  });

  it("refuses what cannot be decoded", async () => {
    const open = () => Promise.reject(new Error("damaged"));
    expect(await fitImage(file(png(20_000, 100)), open)).toBeNull();
  });
});
