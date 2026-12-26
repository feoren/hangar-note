// The callouts' symbols (ADR 0078), one shape per kind so they differ without color; drawn in the
// editor, the preview and the "/" menu.

import type { CalloutKind } from "./callouts";
import type { IconShape } from "./lineIcon";

export const CALLOUT_ICONS: Readonly<Record<CalloutKind, readonly IconShape[]>> = {
  note: [
    ["circle", { cx: "8", cy: "8", r: "6" }],
    ["path", { d: "M8 7.2V11M8 5h.01" }],
  ],
  tip: [["path", { d: "M5.5 10.5a4 4 0 1 1 5 0V12h-5zM6.5 14h3" }]],
  important: [["path", { d: "M2.5 3h11v8H7l-3 2.5V11H2.5zM8 5v2.5M8 9.2h.01" }]],
  warning: [["path", { d: "M8 2.5l6 10.5H2zM8 6.5v3M8 11.3h.01" }]],
  caution: [["path", { d: "M5.5 2h5L14 5.5v5L10.5 14h-5L2 10.5v-5zM8 5v3.5M8 10.8h.01" }]],
};

/** The symbol as markup for the preview: fixed shapes of this file, no data of a note. */
export function calloutSvg(kind: CalloutKind): string {
  const shapes = CALLOUT_ICONS[kind]
    .map(([tag, attributes]) => {
      const given = Object.entries(attributes).map(([name, value]) => ` ${name}="${value}"`);
      return `<${tag}${given.join("")}/>`;
    })
    .join("");
  return `<svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${shapes}</svg>`;
}
