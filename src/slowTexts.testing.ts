// Texts for the tests of the limit on a paragraph (heavyParagraph.ts): harmless signs only.

export const KB = 1024;

export const fill = (unit: string, size: number) =>
  unit.repeat(Math.ceil(size / unit.length)).slice(0, size);

/** Inputs whose parsing grows with the square of the paragraph. */
export const SLOW: readonly [string, string][] = [
  ["a long run of spaces", `x${" ".repeat(256 * KB)}x`],
  ["spaces on a list item's next line", `- a\n${" ".repeat(256 * KB)}x`],
  ["an open link title", `[a]: b "\n${fill("a\n", 256 * KB)}`],
  ["_.", fill("_.", 256 * KB)],
  ["a_ ", fill("a_ ", 256 * KB)],
  ["<http:", fill("<http:", 256 * KB)],
  ["<!A", `x${fill("<!A", 256 * KB)}`],
  ["<!--", `x${fill("<!--", 256 * KB)}`],
  ["<?", `x${fill("<?", 256 * KB)}`],
  ["~~a", fill("~~a", 256 * KB)],
  ["[](", fill("[](", 256 * KB)],
  ["[a](", fill("[a](", 256 * KB)],
  ["![|1](", fill("![|1](", 256 * KB)],
  ["1. ", fill("1. ", 256 * KB)],
];
