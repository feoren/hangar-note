// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";

import { renderMarkdown } from "./markdownPreview";
import { createImageCache } from "./noteImages";
import { drawImage, fillImages } from "./noteImageView";

const PATH = `assets/${"a".repeat(64)}.png`;
const words = { image: "Image", unavailable: "Image not available" };
const scopeWith = (read: () => Promise<unknown>) =>
  createImageCache().scope("", { read, add: () => Promise.resolve(PATH) });
const found = () => Promise.resolve({ mime: "image/png", data: "AAAA" });
const gone = () => Promise.reject(new Error("image-missing"));

function image(root: ParentNode): HTMLImageElement {
  const img = root.querySelector("img");
  if (!img) throw new Error("image missing");
  return img;
}

async function settle() {
  for (let i = 0; i < 12; i++) await Promise.resolve();
}

describe("drawImage", () => {
  it("shows the image under its alternative text, or as an image", async () => {
    for (const [alt, name] of [
      ["Cat", "Cat"],
      ["", "Image"],
    ] as const) {
      const slot = document.createElement("div");
      void drawImage(slot, PATH, alt, scopeWith(found), words);
      await settle();
      expect(image(slot).getAttribute("src")).toBe("data:image/png;base64,AAAA");
      expect(image(slot).alt).toBe(name);
    }
  });

  it("says calmly that an image is not available", async () => {
    const slot = document.createElement("div");
    await drawImage(slot, PATH, "Cat", scopeWith(gone), words);
    expect(slot.querySelector("img")).toBeNull();
    expect(slot.textContent).toBe("Image not available: Cat");
  });

  it("replaces an image the browser cannot decode with the same line", async () => {
    const slot = document.createElement("div");
    const drawn = drawImage(slot, PATH, "", scopeWith(found), words);
    await settle();
    image(slot).dispatchEvent(new Event("error"));
    await drawn;
    expect(slot.textContent).toBe("Image not available");
  });

  it("keeps the place of an image it has shown before", async () => {
    const source = scopeWith(found);
    source.measured(PATH, { width: 400, height: 200 });
    const slot = document.createElement("div");
    void drawImage(slot, PATH, "", source, words);
    await settle();
    expect(slot.style.getPropertyValue("--image-ratio")).toBe("2");
    expect(slot.style.getPropertyValue("--image-width")).toBe("400px");
  });
});

describe("fillImages", () => {
  it("fills the slots of rendered Markdown and nothing else", async () => {
    const root = document.createElement("div");
    root.innerHTML = renderMarkdown(
      `![A "b" <i>](${PATH})\n\n![Net](https://example.com/x.png)\n\n\`![](${PATH})\``,
    );
    const { count } = fillImages(root, scopeWith(found), words);
    await settle();
    expect(count).toBe(1);
    expect(root.querySelectorAll("img")).toHaveLength(1);
    expect(image(root).alt).toBe('A "b" <i>');
    expect(root.textContent).toContain("[Net]");
  });

  it("gives each image the width of its link, and no name one", async () => {
    const root = document.createElement("div");
    root.innerHTML = renderMarkdown(
      `![Cat|300](${PATH}) ![|90](${PATH}) ![Dog|9](${PATH})\n\n| a |\n| - |\n| ![Owl\\|80](${PATH}) |`,
    );
    expect(root.textContent).not.toContain("|3");
    fillImages(root, scopeWith(found), words);
    await settle();
    const slots = [...root.querySelectorAll<HTMLElement>(".note-image")];
    expect(slots.map((slot) => slot.style.getPropertyValue("--image-chosen"))).toEqual([
      "300px",
      "90px",
      "",
      "80px",
    ]);
    expect(slots.map((slot) => image(slot).alt)).toEqual(["Cat", "Image", "Dog|9", "Owl"]);
  });
});
