// @vitest-environment happy-dom
import { describe, expect, it, vi } from "vitest";

import cases from "./withoutImages.cases.json";
import {
  createImageCache,
  fileBase64,
  imageDataUrl,
  imageLinks,
  isImagePath,
  pastedImages,
  withoutCutImageLinks,
  withoutImageLinks,
  withoutImages,
} from "./noteImages";

const HASH = "0123456789abcdef".repeat(4);
const PATH = `assets/${HASH}.png`;
const pathOf = (digit: string) => `assets/${digit.repeat(64)}.png`;

describe("image addresses", () => {
  it("takes only the exact form", () => {
    for (const ext of ["png", "jpg", "gif", "webp"]) {
      expect(isImagePath(`assets/${HASH}.${ext}`)).toBe(true);
    }
    for (const other of [
      `assets/${HASH}.svg`,
      `assets/${HASH}.jpeg`,
      `assets/${HASH.toUpperCase()}.png`,
      `assets/${HASH.slice(1)}.png`,
      `assets/${HASH}0.png`,
      `./${PATH}`,
      `../${PATH}`,
      `/${PATH}`,
      `https://example.com/${PATH}`,
      `${PATH}\n`,
      `${PATH}?x`,
      "",
      null,
      7,
    ]) {
      expect(isImagePath(other), String(other)).toBe(false);
    }
  });

  it("finds the links with their place and alternative text", () => {
    const text = `a ![Cat](${PATH}) b\n![x](https://example.com/x.png)`;
    expect(imageLinks(text)).toEqual([
      { from: 2, to: 2 + `![Cat](${PATH})`.length, alt: "Cat", width: null, path: PATH },
    ]);
    expect(imageLinks(`![Cat|400](${PATH})`)[0]).toMatchObject({ alt: "Cat", width: 400 });
    expect(imageLinks("nothing here")).toEqual([]);
  });
});

describe("texts without image links", () => {
  it("keep the alternative text and never the hash", () => {
    expect(withoutImageLinks(`a ![Cat](${PATH}) b ![](${PATH})`)).toBe("a Cat b ");
    expect(withoutImageLinks("![x](https://example.com/x.png)")).toBe(
      "![x](https://example.com/x.png)",
    );
  });

  it("lose what a cut left of a link, wherever the cut goes through it", () => {
    const link = `![Cat](${PATH})`;
    for (let cut = link.indexOf("(") + 1; cut < link.length; cut++) {
      expect(withoutCutImageLinks(`before ${link.slice(0, cut)}…`), `end ${String(cut)}`).toBe(
        "before Cat…",
      );
    }
    for (let cut = 1; cut < link.length; cut++) {
      const rest = withoutCutImageLinks(`…${link.slice(cut)} after`);
      expect(rest, `start ${String(cut)}`).not.toMatch(/[0-9a-f]{8}|assets|png/);
      expect(rest.endsWith(" after")).toBe(true);
    }
  });

  it("never keep a width or a part of one", () => {
    const link = `![Cat|400](${PATH})`;
    expect(withoutImageLinks(`${link} ![|40](${PATH})!`)).toBe("Cat !");
    for (let cut = "![Cat|4".length; cut < link.length; cut++) {
      const rest = withoutCutImageLinks(`before ${link.slice(0, cut)}…`);
      expect(rest, `end ${String(cut)}`).toBe("before Cat…");
    }
    for (let cut = 1; cut < link.length; cut++) {
      const rest = withoutCutImageLinks(`…${link.slice(cut)} after`);
      expect(rest, `start ${String(cut)}`).not.toMatch(/\d/);
      expect(rest.endsWith(" after")).toBe(true);
    }
  });

  it("leave other cut texts alone", () => {
    expect(withoutCutImageLinks("…see (assets) and a [list]…")).toBe("…see (assets) and a [list]…");
  });
});

describe("pasted images", () => {
  const image = new File(["x"], "image.png", { type: "image/png" });
  const data = (text: string, files: File[]) => ({ getData: () => text, files });

  it("are taken when the clipboard holds no text", () => {
    expect(pastedImages(data("", [image]))).toEqual([image]);
    expect(pastedImages(data(" \n", [image]))).toEqual([image]);
  });

  it("give way to text, and other files are none", () => {
    expect(pastedImages(data("Cell", [image]))).toEqual([]);
    expect(pastedImages(data("", [new File(["x"], "a.txt", { type: "text/plain" })]))).toEqual([]);
    expect(pastedImages(null)).toEqual([]);
  });

  it("are read as plain Base64", async () => {
    expect(await fileBase64(new Blob(["Hello"], { type: "image/png" }))).toBe("SGVsbG8=");
  });
});

describe("imageDataUrl", () => {
  it("takes the four types and Base64 only", () => {
    expect(imageDataUrl({ mime: "image/png", data: "AAAA" })).toBe("data:image/png;base64,AAAA");
    for (const answer of [
      { mime: "image/svg+xml", data: "AAAA" },
      { mime: "text/html", data: "AAAA" },
      { mime: "image/png", data: 'AA"AA' },
      { mime: "image/png", data: "" },
      { mime: "image/png" },
      "AAAA",
      null,
    ]) {
      expect(imageDataUrl(answer)).toBeNull();
    }
  });
});

describe("the image cache", () => {
  const answer = { mime: "image/png", data: "AAAA" };
  const commands = () => ({
    read: vi.fn(() => Promise.resolve<unknown>(answer)),
    add: vi.fn(() => Promise.resolve(PATH)),
  });

  it("reads an image once, also when asked twice at the same time", async () => {
    const calls = commands();
    const scope = createImageCache().scope("a", calls);
    expect(scope.known(PATH)).toBeUndefined();
    const both = await Promise.all([scope.load(PATH), scope.load(PATH)]);
    expect(both[0]).toBe("data:image/png;base64,AAAA");
    expect(both[1]).toBe(both[0]);
    await scope.load(PATH);
    expect(calls.read).toHaveBeenCalledTimes(1);
    expect(scope.known(PATH)).toBe(both[0]);
  });

  it("never asks the backend for another address", async () => {
    const calls = commands();
    const scope = createImageCache().scope("a", calls);
    expect(await scope.load("https://example.com/x.png")).toBeNull();
    expect(calls.read).not.toHaveBeenCalled();
  });

  it("keeps scopes apart and hands out one object per scope", async () => {
    const cache = createImageCache();
    const a = cache.scope("a", commands());
    const b = cache.scope("b", commands());
    await a.load(PATH);
    expect(b.known(PATH)).toBeUndefined();
    expect(cache.scope("a", commands())).toBe(a);
  });

  it("lets the image unused for longest go when it is full", async () => {
    const scope = createImageCache(60).scope("a", commands());
    await scope.load(pathOf("1"));
    await scope.load(pathOf("2"));
    scope.known(pathOf("1"));
    await scope.load(pathOf("3"));
    expect(scope.known(pathOf("2"))).toBeUndefined();
    expect(scope.known(pathOf("1"))).toBeDefined();
    expect(scope.known(pathOf("3"))).toBeDefined();
  });

  it("remembers a missing image but looks for it again", async () => {
    const calls = commands();
    calls.read.mockRejectedValueOnce("image-missing");
    const scope = createImageCache().scope("a", calls);
    expect(await scope.load(PATH)).toBeNull();
    expect(scope.known(PATH)).toBeNull();
    expect(await scope.load(PATH)).not.toBeNull();
    expect(scope.known(PATH)).toBeDefined();
  });

  it("shows an added image without reading it back", async () => {
    const calls = commands();
    const scope = createImageCache().scope("a", calls);
    expect(await scope.add("BBBB")).toBe(PATH);
    expect(scope.known(PATH)).toBe("data:image/png;base64,BBBB");
    expect(calls.read).not.toHaveBeenCalled();
  });

  it("refuses an address of another form from the backend", async () => {
    const calls = commands();
    calls.add.mockResolvedValue("../x.png");
    await expect(createImageCache().scope("a", calls).add("BBBB")).rejects.toThrow();
  });
});

describe("withoutImages", () => {
  // The same cases as the backend's `without_images` (images.rs): a card's line is compared with
  // the file's line through both.
  const filled = (text: string) => text.replaceAll("{hash}", "a3f0".repeat(16));

  it.each(cases)("$name", ({ text, shown }) => {
    expect(withoutImages(filled(text))).toBe(filled(shown));
  });
});
