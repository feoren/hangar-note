import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { CODE_INKS, CODE_TINT, codeInk, codeTint, type CodeInkName } from "./codeColors";
import {
  contrastRatio,
  NOTE_COLORS,
  NOTE_TONES,
  noteTone,
  type CustomColor,
  type Theme,
} from "./colors";

/** The `#rrggbb` tokens of one theme, read from styles.css. */
function tokens(theme: Theme): Record<string, string> {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const selector = theme === "dark" ? ":root {" : ':root[data-theme="light"] {';
  const start = css.indexOf(selector);
  const block = css.slice(start, css.indexOf("}", start));
  return Object.fromEntries(
    Array.from(block.matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6})\s*;/gi), (m) => [
      m[1] ?? "",
      m[2] ?? "",
    ]),
  );
}

function rgb(hex: string): number[] {
  return [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
}

/** CSS `color-mix(in srgb, a share%, b)` of two opaque colors. */
function mix(a: string, b: string, share: number): string {
  const other = rgb(b);
  return `#${rgb(a)
    .map((value, index) =>
      Math.round((value * share) / 100 + (other[index] ?? 0) * (1 - share / 100))
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
}

/** A step of 17 in each channel: 4096 own colors spread over the whole space. */
const COLOR_SPACE: CustomColor[] = Array.from(
  { length: 4096 },
  (_, at): CustomColor => `#${at.toString(16).padStart(3, "0").replace(/./g, "$&$&")}`,
);

const NAMES: CodeInkName[] = ["keyword", "string", "number", "type"];

it("measures every ink", () => {
  expect(Object.keys(CODE_INKS).sort()).toEqual([...NAMES].sort());
});

describe.each(["light", "dark"] as const)("code colors, %s", (theme) => {
  const css = tokens(theme);

  /** Text color and background of every place a note's code is shown. */
  const places: [string, string, string][] = [
    ...NOTE_COLORS.map((color): [string, string, string] => {
      const tone = NOTE_TONES[theme][color];
      return [`note ${color}`, tone.text, tone.background];
    }),
    // The notes area's hangar look draws the open note on the app's surfaces.
    ...(["--bg", "--panel", "--panel-raised"] as const).map((surface): [string, string, string] => [
      surface,
      css["--text"] ?? "",
      css[surface] ?? "",
    ]),
  ];

  it.each(NAMES)("keeps %s at 4.5 : 1 on every note and surface, tinted or not", (name) => {
    const ink = CODE_INKS[name];
    const hue = css[ink.token];
    expect(hue, `${theme} ${ink.token}`).toMatch(/^#[0-9a-f]{6}$/i);
    for (const [place, text, background] of places) {
      const color = mix(hue ?? "", text, ink.share);
      const tinted = mix(text, background, CODE_TINT);
      expect(
        contrastRatio(color, background),
        `${theme} ${name} on ${place}`,
      ).toBeGreaterThanOrEqual(4.5);
      expect(
        contrastRatio(color, tinted),
        `${theme} ${name} on tinted ${place}`,
      ).toBeGreaterThanOrEqual(4.5);
    }
  });

  it.each(NAMES)("keeps %s at 4.5 : 1 on every own color, tinted or not", (name) => {
    const ink = CODE_INKS[name];
    const misses: string[] = [];
    for (const own of COLOR_SPACE) {
      const { text, background } = noteTone(own, theme);
      const color = mix(css[ink.token] ?? "", text, ink.share);
      const tinted = mix(text, background, CODE_TINT);
      const least = Math.min(contrastRatio(color, background), contrastRatio(color, tinted));
      if (!(least >= 4.5)) misses.push(`${own}: ${least.toFixed(2)}`);
    }
    expect(misses.slice(0, 10)).toEqual([]);
  });

  it("keeps the note's text and muted tone readable on the tint", () => {
    for (const color of NOTE_COLORS) {
      const tone = NOTE_TONES[theme][color];
      const tinted = mix(tone.text, tone.background, CODE_TINT);
      expect(contrastRatio(tone.text, tinted)).toBeGreaterThanOrEqual(4.5);
      expect(contrastRatio(tone.muted, tinted), `${theme} ${color}`).toBeGreaterThanOrEqual(4.5);
    }
    // The hangar look's notes area draws the open note on --bg with the app's text and muted
    // tones (.note-pane in styles.css); comments in code take the muted tone there.
    const text = css["--text"] ?? "";
    const tinted = mix(text, css["--bg"] ?? "", CODE_TINT);
    expect(contrastRatio(text, tinted), `${theme} --text on tinted --bg`).toBeGreaterThanOrEqual(
      4.5,
    );
    expect(
      contrastRatio(css["--muted"] ?? "", tinted),
      `${theme} --muted on tinted --bg`,
    ).toBeGreaterThanOrEqual(4.5);
  });
});

describe("codeInk", () => {
  it("mixes the token with the note's text color in CSS", () => {
    expect(codeInk("string")).toBe("color-mix(in srgb, var(--ok) 75%, var(--note-text))");
    expect(codeTint()).toBe("color-mix(in srgb, var(--note-text) 6%, transparent)");
  });
});
