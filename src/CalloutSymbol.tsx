// A callout's symbol for React (ADR 0078): the shapes of calloutIcons.ts in the menus' icon frame.

import { createElement } from "react";

import { CALLOUT_ICONS } from "./calloutIcons";
import type { CalloutKind } from "./callouts";

export function CalloutSymbol({ kind, size }: { kind: CalloutKind; size: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {CALLOUT_ICONS[kind].map(([tag, attributes], index) =>
        createElement(tag, { key: index, ...attributes }),
      )}
    </svg>
  );
}
