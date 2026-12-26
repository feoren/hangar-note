// How much room the notes list and the sidebar give their entries (ADR 0081). The sizes are
// density.css; "normal" sets nothing, so it looks as if there were no choice.

import type { MessageKey } from "./i18n";

export const DENSITIES = ["compact", "normal", "airy"] as const;
export type Density = (typeof DENSITIES)[number];

export const DENSITY_NAMES: Readonly<Record<Density, MessageKey>> = {
  compact: "settings.densityCompact",
  normal: "settings.densityNormal",
  airy: "settings.densityAiry",
};

/** A missing or unknown value (another version's) reads as "normal". */
export function densityOf(value: unknown): Density {
  return DENSITIES.find((density) => density === value) ?? "normal";
}

export function applyDensity(density: Density): void {
  const root = document.documentElement;
  if (density === "normal") delete root.dataset.density;
  else root.dataset.density = density;
}
