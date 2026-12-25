// The note colors: sixteen fixed ones (ADR 0001, 0041), each with a light and a dark variant, and
// the person's own (`#rrggbb`), whose variants `customTone` computes. Text, the muted icons in
// the header and links keep at least 4.5 : 1 against their background in both themes
// (colors.test.ts measures it). The app chrome around the notes uses Hangar's tokens instead
// (styles.css).

import type { MessageKey, Translate } from "./i18n";

export type FixedColor =
  | "lemon"
  | "peach"
  | "mint"
  | "sky"
  | "lilac"
  | "rose"
  | "sand"
  | "slate"
  | "coral"
  | "amber"
  | "lime"
  | "teal"
  | "indigo"
  | "violet"
  | "cocoa"
  | "snow";
/** A color of the person's own, `#rrggbb` in lower case. */
export type CustomColor = `#${string}`;
export type NoteColor = FixedColor | CustomColor;
export type Theme = "light" | "dark";

export const NOTE_COLORS: readonly FixedColor[] = [
  "lemon",
  "peach",
  "mint",
  "sky",
  "lilac",
  "rose",
  "sand",
  "slate",
  "coral",
  "amber",
  "lime",
  "teal",
  "indigo",
  "violet",
  "cocoa",
  "snow",
];

/** One color of the person's palette; `name` is empty while it has none. */
export interface OwnColor {
  color: CustomColor;
  name: string;
}

/** The backend's limit (`MAX_OWN_COLORS` in palette.rs). */
export const MAX_OWN_COLORS = 24;

export interface NoteTone {
  /** The note's body. */
  background: string;
  /** The header row and the formatting bar, a step stronger. */
  header: string;
  text: string;
  /** Icons and placeholder text. */
  muted: string;
  /**
   * The color as a thin edge on the app's own surfaces (a list row, the top of the open note): a
   * stronger tone that keeps 3 : 1 against the background, the panel and the hover surface of its
   * theme (colors.test.ts reads them from styles.css).
   */
  edge: string;
}

const LIGHT_TEXT = "#1f2328";
const LIGHT_MUTED = "#4b525a";
const DARK_TEXT = "#e6edf3";
const DARK_MUTED = "#b3bcc6";

function light(background: string, header: string, edge: string): NoteTone {
  return { background, header, text: LIGHT_TEXT, muted: LIGHT_MUTED, edge };
}

function dark(background: string, header: string, edge: string): NoteTone {
  return { background, header, text: DARK_TEXT, muted: DARK_MUTED, edge };
}

export const NOTE_TONES: Record<Theme, Record<FixedColor, NoteTone>> = {
  light: {
    lemon: light("#fff7c2", "#fbec9a", "#8f7600"),
    peach: light("#ffe6d1", "#fdd3b0", "#c25a16"),
    mint: light("#dcf5e5", "#c3ecd2", "#2f8a5e"),
    sky: light("#dcedfd", "#c5e0fa", "#3b82d6"),
    lilac: light("#ede5ff", "#ddd0fb", "#8a63d2"),
    rose: light("#ffe2eb", "#fbcbda", "#c94473"),
    sand: light("#f4ecdc", "#e9dcc4", "#96764a"),
    slate: light("#e5e9ef", "#d3dae3", "#6e7781"),
    coral: light("#ffd9cf", "#ffbfae", "#b8462f"),
    amber: light("#ffe8ae", "#ffd469", "#8a5c00"),
    lime: light("#ebfab8", "#d6f07c", "#587a00"),
    teal: light("#cdf3f0", "#9fe6e0", "#0c7672"),
    indigo: light("#dbe0ff", "#c3cafd", "#4550c4"),
    violet: light("#f6d9fb", "#edbbf7", "#9b34ad"),
    cocoa: light("#f1e2d8", "#e3cbbb", "#85492f"),
    snow: light("#fdfdfc", "#f3f3f1", "#60605a"),
  },
  dark: {
    lemon: dark("#3a3415", "#47401a", "#e3c84a"),
    peach: dark("#3e2a1c", "#4b3322", "#f0955a"),
    mint: dark("#1d382a", "#244433", "#5cc08b"),
    sky: dark("#1b2f46", "#223a55", "#5aa9ff"),
    lilac: dark("#2e2645", "#382e54", "#a98bf0"),
    rose: dark("#40232f", "#4d2a39", "#ee77a0"),
    sand: dark("#383127", "#443c30", "#cbb08a"),
    slate: dark("#262d36", "#303843", "#8592a3"),
    coral: dark("#4a211a", "#5a2a20", "#ff7f66"),
    amber: dark("#472f00", "#573a02", "#f2ad1c"),
    lime: dark("#2a3708", "#34440b", "#a3d12a"),
    teal: dark("#08393b", "#0d484a", "#2fc4bd"),
    indigo: dark("#222457", "#2b2e6b", "#8f97ff"),
    violet: dark("#421a48", "#512258", "#e070ee"),
    cocoa: dark("#33201a", "#432b22", "#c4876a"),
    snow: dark("#35363a", "#424347", "#d2d3d6"),
  },
};

export function isCustomColor(value: unknown): value is CustomColor {
  return typeof value === "string" && /^#[0-9a-f]{6}$/.test(value);
}

export function isNoteColor(value: unknown): value is NoteColor {
  return NOTE_COLORS.some((color) => color === value) || isCustomColor(value);
}

/**
 * The colors a picker or a menu offers: the fixed ones, the person's own, then each of `also` that
 * is neither (the color a note still has after it left the palette).
 */
export function paletteColors(
  own: readonly OwnColor[],
  also: Iterable<NoteColor> = [],
): NoteColor[] {
  const colors = new Set<NoteColor>([...NOTE_COLORS, ...own.map((each) => each.color)]);
  for (const color of also) colors.add(color);
  return [...colors];
}

export function colorLabelKey(color: FixedColor): MessageKey {
  return `color.${color}`;
}

/** The color's name in the UI language; an own color is told by its value. */
export function defaultColorName(color: NoteColor, t: Translate): string {
  return isCustomColor(color) ? t("color.custom", { hex: color }) : t(colorLabelKey(color));
}

/** The person's own name of a color, else [`defaultColorName`]. */
export function colorName(
  color: NoteColor,
  names: Partial<Record<NoteColor, string>>,
  t: Translate,
): string {
  const own = names[color]?.trim();
  return own !== undefined && own !== "" ? own : defaultColorName(color, t);
}

/** Every name the person gave a color, an own color's included. */
export function allColorNames(
  names: Partial<Record<NoteColor, string>>,
  own: readonly OwnColor[],
): Partial<Record<NoteColor, string>> {
  const all: Partial<Record<NoteColor, string>> = { ...names };
  for (const { color, name } of own) if (name !== "") all[color] = name;
  return all;
}

/** The backend's limit (`MAX_COLOR_NAME_CHARS` in settings.rs). */
export const MAX_COLOR_NAME_LENGTH = 40;

/** The names with `color` set to `name`; a blank name removes the color's own name. */
export function withColorName(
  names: Partial<Record<NoteColor, string>>,
  color: NoteColor,
  name: string,
): Partial<Record<NoteColor, string>> {
  const clean = Array.from(name.replace(/\s+/g, " ").trim())
    .slice(0, MAX_COLOR_NAME_LENGTH)
    .join("");
  const next: Partial<Record<NoteColor, string>> = {};
  for (const other of NOTE_COLORS) {
    const value = other === color ? clean : names[other];
    if (value !== undefined && value !== "") next[other] = value;
  }
  return next;
}

/** Hue in degrees, saturation and lightness from 0 to 1. */
export function hexToHsl(hex: CustomColor): { h: number; s: number; l: number } {
  const [r = 0, g = 0, b = 0] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const chroma = max - min;
  const l = (max + min) / 2;
  if (chroma === 0) return { h: 0, s: 0, l };
  const sixth =
    max === r ? (g - b) / chroma : max === g ? (b - r) / chroma + 2 : (r - g) / chroma + 4;
  return { h: (sixth * 60 + 360) % 360, s: chroma / (1 - Math.abs(2 * l - 1)), l };
}

export function hslToHex(h: number, s: number, l: number): CustomColor {
  const amount = s * Math.min(l, 1 - l);
  const part = (n: number) => {
    const k = (n + h / 30) % 12;
    const value = l - amount * Math.max(-1, Math.min(k - 3, 9 - k, 1));
    return Math.round(value * 255)
      .toString(16)
      .padStart(2, "0");
  };
  return `#${part(0)}${part(8)}${part(4)}`;
}

/**
 * How strong an own color is, 0 to 1: its saturation, limited by how far it really is from gray.
 * The saturation of a color close to white or black is large for a tint nobody sees, and would
 * turn `#fffffe` into a strong yellow. The colors of the picker's sliders keep their value.
 */
export function strengthOf(color: CustomColor): number {
  const { s, l } = hexToHsl(color);
  // HSL's chroma, over the chroma of a full slider color (lightness 0.55).
  return Math.min(s, (s * (1 - Math.abs(2 * l - 1))) / 0.9);
}

/** The color of `h` and `s` whose WCAG luminance is `target`: lightness found by halving. */
function atLuminance(h: number, s: number, target: number): string {
  let low = 0;
  let high = 1;
  for (let step = 0; step < 20; step++) {
    const middle = (low + high) / 2;
    if (luminance(hslToHex(h, s, middle)) < target) low = middle;
    else high = middle;
  }
  return hslToHex(h, s, (low + high) / 2);
}

/**
 * The surfaces of an own color (ADR 0041). Only its hue and strength count: each surface gets a
 * fixed brightness, so texts, accent and edge keep their contrast whatever the person picked.
 */
export function customTone(color: CustomColor, theme: Theme): NoteTone {
  const { h } = hexToHsl(color);
  const s = strengthOf(color);
  return theme === "light"
    ? light(atLuminance(h, s, 0.84), atLuminance(h, s, 0.71), atLuminance(h, s * 0.85, 0.16))
    : dark(
        atLuminance(h, s * 0.6, 0.027),
        atLuminance(h, s * 0.6, 0.042),
        atLuminance(h, s * 0.8, 0.32),
      );
}

/** Anything that is no color (it never reaches a style) reads as Lemon, as in the backend. */
export function noteTone(color: NoteColor, theme: Theme): NoteTone {
  if (isCustomColor(color)) return customTone(color, theme);
  return NOTE_TONES[theme][NOTE_COLORS.includes(color) ? color : "lemon"];
}

/**
 * The color of a swatch or a filter dot: the light header tone in both themes. The dark tones are
 * too quiet for a small dot, and the color menu, the filter and the settings show the same tone.
 */
export function swatchColor(color: NoteColor): string {
  return noteTone(color, "light").header;
}

/**
 * A small color mark (a category's dot, the sidebar's square) as CSS custom properties: the
 * swatch tone inside, the note's stronger edge tone around it, so it reads on every surface.
 */
export function swatchVariables(color: NoteColor, theme: Theme): Record<string, string> {
  return { "--dot": swatchColor(color), "--edge": noteTone(color, theme).edge };
}

/** The tone as CSS custom properties for the note window's root. */
export function toneVariables(tone: NoteTone): Record<string, string> {
  return {
    "--note-bg": tone.background,
    "--note-head": tone.header,
    "--note-text": tone.text,
    "--note-muted": tone.muted,
    // Links and ticked checkboxes: the accent the person chose (appearance.ts).
    "--note-accent": "var(--accent)",
    "--note-edge": tone.edge,
  };
}

/**
 * An open note of the notes area as CSS custom properties, for the pane and for its head (ADR
 * 0057). Calm: the pane keeps the color set's own surfaces and inks (`.note-pane` in styles.css)
 * and knows the note's edge alone, the head is the note's. Full: the whole pane is the note's.
 */
export function openNoteVariables(
  tone: NoteTone,
  tint: "calm" | "full",
): { pane: Record<string, string>; head: Record<string, string> } {
  const all = toneVariables(tone);
  return { pane: tint === "full" ? all : { "--note-edge": tone.edge }, head: all };
}

/**
 * The tone as CSS custom properties for a row of the notes list: the edge always, the rest tints
 * the row while it is the chosen one (styles.css). Text, meta and the checklist count keep 4.5 : 1
 * on the row, the tools' hover surface is the header tone (colors.test.ts).
 */
export function rowToneVariables(tone: NoteTone): Record<string, string> {
  return {
    "--note-edge": tone.edge,
    "--row-bg": tone.background,
    "--row-head": tone.header,
    "--row-text": tone.text,
    "--row-muted": tone.muted,
    "--row-accent": "var(--accent)",
  };
}

function channel(value: number): number {
  const c = value / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** WCAG 2 relative luminance of `#rrggbb`. */
export function luminance(hex: string): number {
  const match = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(hex);
  if (!match) throw new Error(`not a #rrggbb color: ${hex}`);
  const [r, g, b] = [match[1], match[2], match[3]].map((part) =>
    channel(parseInt(part ?? "0", 16)),
  );
  return 0.2126 * (r ?? 0) + 0.7152 * (g ?? 0) + 0.0722 * (b ?? 0);
}

/** WCAG 2 contrast ratio, 1 to 21. */
export function contrastRatio(a: string, b: string): number {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return ((high ?? 0) + 0.05) / ((low ?? 0) + 0.05);
}
