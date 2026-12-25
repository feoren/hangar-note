import { describe, expect, it, vi } from "vitest";

import {
  fileLinks,
  fileMarkdown,
  fileNameOf,
  fileScope,
  fileType,
  isFilePath,
  MAX_FILE_BYTES,
  parseFileInfo,
  type FileBackend,
} from "./noteFiles";

const HASH = "0123456789abcdef".repeat(2);
const PATH = `files/${HASH}/Plan.pdf`;

function backend(): FileBackend {
  return {
    read: vi.fn(() => Promise.resolve({ name: "Plan.pdf", size: 3, action: "open" })),
    open: vi.fn(() => Promise.resolve("open")),
    add: vi.fn((name: string) => Promise.resolve({ address: PATH, name })),
    pick: vi.fn(() => Promise.resolve({ files: [], failed: null })),
  };
}

describe("the address of an attached file", () => {
  it("is the folder, 32 hex digits and a plain name", () => {
    expect(fileNameOf(PATH)).toBe("Plan.pdf");
    expect(fileNameOf(`files/${HASH}/a%20b%20%281%29.txt`)).toBe("a b (1).txt");
  });

  it("is nothing else", () => {
    for (const address of [
      "files/abc/x.pdf",
      `files/${HASH}/`,
      `files/${HASH}/%2E%2E`,
      `files/${HASH}/a%2Fb`,
      `files/${HASH}/a%5Cb`,
      `files/${HASH}/C%3Ax`,
      `files/${HASH}/%E0%A4%A`,
      `files/${HASH}/a/b`,
      `../files/${HASH}/x.pdf`,
      `https://example.com/files/${HASH}/x.pdf`,
    ]) {
      expect(isFilePath(address), address).toBe(false);
    }
  });
});

describe("links to attached files", () => {
  it("are found with their place, not as images of them", () => {
    const text = `see [Plan](${PATH}) and [x](files/nope)`;
    expect(fileLinks(text)).toEqual([
      { from: 4, to: text.indexOf(" and"), path: PATH, name: "Plan.pdf" },
    ]);
  });

  it("are written with the file's name", () => {
    expect(fileMarkdown({ address: PATH, name: "Plan [2].pdf" })).toBe(`[Plan 2.pdf](${PATH})`);
  });

  it("name the type by the extension", () => {
    expect(fileType("Plan.pdf")).toBe("PDF");
    expect(fileType("Makefile")).toBeNull();
    expect(fileType(".env")).toBeNull();
  });
});

describe("the files of a scope", () => {
  it("read only a well formed answer", async () => {
    expect(parseFileInfo({ name: "a", size: 1, action: "run" })).toBeNull();
    const real = backend();
    await expect(fileScope(real).info(PATH)).resolves.toEqual({
      name: "Plan.pdf",
      size: 3,
      action: "open",
    });
  });

  it("ask the backend for nothing that is no attached file", async () => {
    const real = backend();
    await expect(fileScope(real).info("../x")).resolves.toBeNull();
    await fileScope(real).open("C:\\x.exe", "open");
    expect(real.read).not.toHaveBeenCalled();
    expect(real.open).not.toHaveBeenCalled();
  });

  it("refuse a file over the limit before reading it", async () => {
    const real = backend();
    const file = new File(["x"], "big.bin");
    Object.defineProperty(file, "size", { value: MAX_FILE_BYTES + 1 });
    await expect(fileScope(real).add(file)).rejects.toBe("file-too-large");
    expect(real.add).not.toHaveBeenCalled();
  });
});
