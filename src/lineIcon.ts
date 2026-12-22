// Line icons drawn without React, for what CodeMirror puts into the page (editor.ts,
// editorFormatBar.ts). Same grid and stroke as icons.tsx.

const SVG = "http://www.w3.org/2000/svg";

/** One shape of an icon: its element and the attributes of it. */
export type IconShape = readonly [string, Readonly<Record<string, string>>];

/** An icon on the 16 by 16 grid, `size` pixels wide, hidden from screen readers. */
export function lineIcon(shapes: readonly IconShape[], size: number): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  for (const [name, value] of [
    ["width", String(size)],
    ["height", String(size)],
    ["viewBox", "0 0 16 16"],
    ["fill", "none"],
    ["stroke", "currentColor"],
    ["stroke-width", "1.5"],
    ["stroke-linecap", "round"],
    ["stroke-linejoin", "round"],
    ["aria-hidden", "true"],
  ] as const) {
    svg.setAttribute(name, value);
  }
  for (const [tag, attributes] of shapes) {
    const shape = document.createElementNS(SVG, tag);
    for (const [name, value] of Object.entries(attributes)) shape.setAttribute(name, value);
    svg.append(shape);
  }
  return svg;
}
