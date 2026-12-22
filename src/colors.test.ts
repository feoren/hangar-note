import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import {
  colorLabelKey,
  contrastRatio,
  isNoteColor,
  NOTE_COLORS,
  NOTE_TONES,
  rowToneVariables,
  strengthOf,
  swatchColor,
  swatchVariables,
  hslToHex,
  noteTone,
  type CustomColor,
  type FixedColor,
} from "./colors";
import { DICTIONARIES } from "./allDictionaries";

/** A step of 17 in each channel: 4096 colors spread over the whole space. */
const COLOR_SPACE: readonly CustomColor[] = (() => {
  const steps = Array.from({ length: 16 }, (_, n) => (n * 17).toString(16).padStart(2, "0"));
  return steps.flatMap((r) => steps.flatMap((g) => steps.map((b): CustomColor => `#${r}${g}${b}`)));
})();

describe("note colors", () => {
  it("are the eight colors of ADR 0001, Lemon first, then eight more (ADR 0041)", () => {
    expect(NOTE_COLORS).toEqual([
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
    ]);
    expect(isNoteColor("mint")).toBe(true);
    expect(isNoteColor("red")).toBe(false);
  });

  it.each(["light", "dark"] as const)("keep text at 4.5 : 1 in the %s theme", (theme) => {
    for (const color of NOTE_COLORS) {
      const tone = NOTE_TONES[theme][color];
      for (const [name, foreground, background] of [
        ["text on body", tone.text, tone.background],
        ["text on header", tone.text, tone.header],
        ["muted on body", tone.muted, tone.background],
        ["muted on header", tone.muted, tone.header],
        ["link on body", tone.accent, tone.background],
      ] as const) {
        expect(
          contrastRatio(foreground, background),
          `${theme} ${color}: ${name}`,
        ).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it.each(["light", "dark"] as const)(
    "keep their edge at 3 : 1 on every surface of the %s theme",
    (theme) => {
      // The surfaces a row or the open note sits on, read from the tokens themselves.
      const surfaces = chromeTokens(theme);
      for (const color of NOTE_COLORS) {
        for (const surface of ["--bg", "--panel", "--panel-raised", "--hover"] as const) {
          const background = surfaces[surface];
          expect(background, `${theme} ${surface}`).toMatch(/^#[0-9a-f]{6}$/i);
          expect(
            contrastRatio(NOTE_TONES[theme][color].edge, background ?? ""),
            `${theme} ${color} edge on ${surface}`,
          ).toBeGreaterThanOrEqual(3);
        }
      }
    },
  );

  it("measure the edges of Mint and Sand on the hover surface, which the draft missed", () => {
    expect(contrastRatio(NOTE_TONES.light.mint.edge, "#e6eaef")).toBeGreaterThanOrEqual(3);
    expect(contrastRatio(NOTE_TONES.light.sand.edge, "#e6eaef")).toBeGreaterThanOrEqual(3);
  });

  it("stay apart from each other within a theme", () => {
    for (const theme of ["light", "dark"] as const) {
      const backgrounds = NOTE_COLORS.map((color) => NOTE_TONES[theme][color].background);
      expect(new Set(backgrounds).size).toBe(NOTE_COLORS.length);
    }
  });

  it.each(["light", "dark"] as const)(
    "keep a chosen list row readable in its color in the %s theme",
    (theme) => {
      for (const color of NOTE_COLORS) {
        const row = rowToneVariables(NOTE_TONES[theme][color]);
        const v = (name: string): string => {
          const value = row[name];
          expect(value, `${theme} ${color} ${name}`).toMatch(/^#[0-9a-f]{6}$/i);
          return value ?? "";
        };
        // [what, foreground, background, minimum]: 4.5 for the title, and the meta, the excerpt,
        // the checklist count and the tool icons hold it as well (3 would be enough for them).
        for (const [name, foreground, background, minimum] of [
          ["title", v("--row-text"), v("--row-bg"), 4.5],
          ["meta and excerpt", v("--row-muted"), v("--row-bg"), 4.5],
          ["finished checklist count", v("--row-accent"), v("--row-bg"), 4.5],
          ["color edge", v("--note-edge"), v("--row-bg"), 3],
          ["tool icon on its hover surface", v("--row-text"), v("--row-head"), 4.5],
          ["tool icon at rest", v("--row-muted"), v("--row-bg"), 3],
        ] as const) {
          expect(
            contrastRatio(foreground, background),
            `${theme} ${color}: ${name}`,
          ).toBeGreaterThanOrEqual(minimum);
        }
      }
    },
  );

  it.each(["light", "dark"] as const)(
    "keep line numbers at 4.5 : 1 on their darker column in the %s theme",
    (theme) => {
      const chrome = chromeTokens(theme);
      const shade = numberShade(theme);
      // The eight colors, and a note without one on the app's own background.
      const notes = [
        ...NOTE_COLORS.map((color) => NOTE_TONES[theme][color]),
        { background: chrome["--bg"] ?? "", muted: chrome["--muted"] ?? "" },
      ];
      for (const { background, muted } of notes) {
        const surface = background.replace(/[0-9a-f]{2}/gi, (channel) =>
          Math.round(Number.parseInt(channel, 16) * (1 - shade))
            .toString(16)
            .padStart(2, "0"),
        );
        expect(
          contrastRatio(muted, surface),
          `${theme} ${muted} on ${surface}`,
        ).toBeGreaterThanOrEqual(4.5);
      }
    },
  );

  it("have a name in every language", () => {
    for (const color of NOTE_COLORS) {
      for (const dictionary of Object.values(DICTIONARIES)) {
        expect(dictionary[colorLabelKey(color)]).toBeTruthy();
      }
    }
  });

  it("measure contrast as WCAG does", () => {
    expect(contrastRatio("#000000", "#ffffff")).toBeCloseTo(21, 5);
    expect(contrastRatio("#ffffff", "#ffffff")).toBeCloseTo(1, 5);
    expect(contrastRatio("#767676", "#ffffff")).toBeCloseTo(4.54, 2);
  });
});

/** The share of black in the column of line numbers (`--number-shade`), 0 to 1. */
function numberShade(theme: "light" | "dark"): number {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const [dark, light] = Array.from(css.matchAll(/--number-shade:\s*(\d+)%;/g), (m) => m[1]);
  const share = Number(theme === "dark" ? dark : light);
  expect(share).toBeGreaterThan(0);
  return share / 100;
}

/** The custom properties of a theme in styles.css: dark in `:root`, light in its own block. */
function chromeTokens(theme: "light" | "dark"): Record<string, string> {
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

/** Every surface text and controls sit on, in the three looks (ADR 0004). */
const SURFACES = ["--bg", "--panel", "--panel-raised", "--hover", "--selected", "--table"] as const;

describe.each(["light", "dark"] as const)("the surfaces of the three looks, %s", (theme) => {
  const tokens = chromeTokens(theme);
  const token = (name: string): string => {
    const value = tokens[name];
    expect(value, `${theme} ${name}`).toMatch(/^#[0-9a-f]{6}$/i);
    return value ?? "";
  };

  it("keep text and muted text at 4.5 : 1 on each of them", () => {
    for (const surface of SURFACES) {
      for (const foreground of ["--text", "--muted"]) {
        expect(
          contrastRatio(token(foreground), token(surface)),
          `${theme} ${foreground} on ${surface}`,
        ).toBeGreaterThanOrEqual(4.5);
      }
    }
  });

  it("keep the accent (focus ring, check marks, chosen card) at 3 : 1 on each of them", () => {
    for (const surface of SURFACES) {
      expect(
        contrastRatio(token("--accent"), token(surface)),
        `${theme} accent on ${surface}`,
      ).toBeGreaterThanOrEqual(3);
    }
  });

  it("keep link buttons (the accent as text) at 4.5 : 1 where they sit", () => {
    // Footers on --bg, the status bar and the sidebar on --panel, "All colors" on the table.
    for (const surface of ["--bg", "--panel", "--table"]) {
      expect(
        contrastRatio(token("--accent"), token(surface)),
        `${theme} link on ${surface}`,
      ).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("keep every note color's edge at 3 : 1 on the paper table and a chosen row", () => {
    for (const color of NOTE_COLORS) {
      for (const surface of ["--selected", "--table"]) {
        expect(
          contrastRatio(NOTE_TONES[theme][color].edge, token(surface)),
          `${theme} ${color} edge on ${surface}`,
        ).toBeGreaterThanOrEqual(3);
      }
    }
  });

  it("keep the paper toast, the chosen scope tab and the saved dot readable", () => {
    // The toast and a chosen tab turn the colors around: --bg (or the table) on --text.
    expect(contrastRatio(token("--bg"), token("--text"))).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(token("--table"), token("--text"))).toBeGreaterThanOrEqual(4.5);
    // The dot of "Saved" in the hangar status bar.
    expect(contrastRatio(token("--ok"), token("--panel"))).toBeGreaterThanOrEqual(3);
  });

  it("keep Hangar Drive's badges and dots apart from every surface and note header", () => {
    const grounds = [
      ...SURFACES.map((surface) => [surface, token(surface)] as const),
      ...NOTE_COLORS.map((color) => [`${color} header`, NOTE_TONES[theme][color].header] as const),
    ];
    for (const fill of ["--drive", "--warn", "--muted"]) {
      for (const [name, ground] of grounds) {
        expect(
          contrastRatio(token(fill), ground),
          `${theme} ${fill} on ${name}`,
        ).toBeGreaterThanOrEqual(3);
      }
    }
    // The glyphs inside the badges: check, "!" and the quiet clock.
    expect(contrastRatio(token("--on-drive"), token("--drive"))).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(token("--on-warn"), token("--warn"))).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(token("--panel"), token("--muted"))).toBeGreaterThanOrEqual(4.5);
    // The warning stays apart from the accent, so "take a look" never reads as a choice.
    expect(token("--warn")).not.toBe(token("--accent"));
  });

  it("keep the update pill readable and apart from every surface and note header", () => {
    // The pill (UpdatePillButton.tsx) sits beside the look switch: on the notes' surfaces and on
    // the open note's header in the hangar look.
    const grounds = [
      ...(["--bg", "--panel", "--table"] as const).map((name) => [name, token(name)] as const),
      ...NOTE_COLORS.map((color) => [`${color} header`, NOTE_TONES[theme][color].header] as const),
    ];
    for (const [name, ground] of grounds) {
      expect(
        contrastRatio(token("--primary"), ground),
        `${theme} pill on ${name}`,
      ).toBeGreaterThanOrEqual(3);
    }
    // Its label, at rest and on hover.
    for (const fill of ["--primary", "--primary-hover"]) {
      expect(
        contrastRatio(token("--on-primary"), token(fill)),
        `${theme} label on ${fill}`,
      ).toBeGreaterThanOrEqual(4.5);
    }
    // Installing, the pill is an outline: the accent as text on the surfaces, the note's own
    // text color on its header (styles.css).
    for (const surface of ["--bg", "--panel", "--table"]) {
      expect(
        contrastRatio(token("--accent"), token(surface)),
        `${theme} installing pill on ${surface}`,
      ).toBeGreaterThanOrEqual(4.5);
    }
    for (const color of NOTE_COLORS) {
      const tone = NOTE_TONES[theme][color];
      expect(
        contrastRatio(tone.text, tone.header),
        `${theme} installing pill on the ${color} header`,
      ).toBeGreaterThanOrEqual(4.5);
    }
  });

  // Ticked checkboxes and links inside a note use the app's accent, the logo's orange.
  it("give links and check marks in every note the app's accent", () => {
    for (const color of NOTE_COLORS) {
      expect(NOTE_TONES[theme][color].accent, `${theme} ${color}`).toBe(token("--accent"));
    }
  });

  it("keep a card's color strip, its focus ring and the sheet's links visible on the note", () => {
    for (const color of NOTE_COLORS) {
      const tone = NOTE_TONES[theme][color];
      expect(
        contrastRatio(tone.edge, tone.background),
        `${theme} ${color} strip on its card`,
      ).toBeGreaterThanOrEqual(3);
      expect(
        contrastRatio(token("--accent"), tone.background),
        `${theme} ${color} focus ring on its card`,
      ).toBeGreaterThanOrEqual(3);
      // The hangar look's color dot in the note's header has a ring in the note's text color
      // (styles.css), which "text on header" above keeps at 4.5 : 1.
      // The sheet's footer is the note's header tone, where the accent misses 4.5 : 1 (light
      // Lilac, 4.38): its link buttons use the note's text color, underlined (styles.css).
      expect(
        contrastRatio(tone.text, tone.header),
        `${theme} ${color} link in the sheet's footer`,
      ).toBeGreaterThanOrEqual(4.5);
    }
  });
});

describe("small color marks", () => {
  it("fill with the swatch tone and ring with the note's edge of the shown theme", () => {
    expect(swatchVariables("sky", "dark")).toEqual({
      "--dot": swatchColor("sky"),
      "--edge": NOTE_TONES.dark.sky.edge,
    });
    expect(swatchVariables("sky", "light")["--edge"]).toBe(NOTE_TONES.light.sky.edge);
  });
});

describe.each(["light", "dark"] as const)("an own color near white or black, %s", (theme) => {
  /** How far a color is from gray: the spread of its channels, 0 to 255. */
  const spread = (hex: string) => {
    const channels = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
    return Math.max(...channels) - Math.min(...channels);
  };

  // By saturation alone these are as strong as pure yellow and pure blue.
  it.each([
    ["#fffffe", 16],
    ["#fefefe", 0],
    ["#000010", 24],
    ["#fffdf5", 40],
  ] as const)("stays quiet: %s", (color, most) => {
    const tone = noteTone(color, theme);
    for (const surface of [tone.background, tone.header, tone.edge]) {
      expect(spread(surface)).toBeLessThanOrEqual(most);
    }
  });
});

describe("the strength of an own color", () => {
  it("is what the slider said for a color from the sliders", () => {
    for (let h = 0; h < 360; h += 7) {
      for (let strength = 0; strength <= 100; strength += 5) {
        expect(Math.round(strengthOf(hslToHex(h, strength / 100, 0.55)) * 100)).toBe(strength);
      }
    }
  });
});

describe.each(["light", "dark"] as const)("own colors, %s", (theme) => {
  it("hold the contrast of the fixed colors over the whole color space", () => {
    const chrome = chromeTokens(theme);
    const shade = numberShade(theme);
    const darker = (hex: string) =>
      hex.replace(/[0-9a-f]{2}/gi, (part) =>
        Math.round(Number.parseInt(part, 16) * (1 - shade))
          .toString(16)
          .padStart(2, "0"),
      );
    const token = (name: string) => chrome[name] ?? "";
    /** The pairs that miss their minimum, so a failure names them all at once. */
    const misses: string[] = [];
    for (const color of COLOR_SPACE) {
      const tone = noteTone(color, theme);
      const need = (what: string, a: string, b: string, minimum: number) => {
        const ratio = contrastRatio(a, b);
        if (ratio < minimum) misses.push(`${color} ${what}: ${ratio.toFixed(2)}`);
      };
      need("text on body", tone.text, tone.background, 4.5);
      need("text on header", tone.text, tone.header, 4.5);
      need("muted on body", tone.muted, tone.background, 4.5);
      need("muted on header", tone.muted, tone.header, 4.5);
      need("link on body", tone.accent, tone.background, 4.5);
      need("line numbers", tone.muted, darker(tone.background), 4.5);
      need("edge on its note", tone.edge, tone.background, 3);
      for (const surface of SURFACES) need(`edge on ${surface}`, tone.edge, token(surface), 3);
      for (const fill of ["--drive", "--warn", "--muted", "--primary"]) {
        need(`${fill} on header`, token(fill), tone.header, 3);
      }
    }
    expect(misses.slice(0, 10)).toEqual([]);
  });
});

describe("the sixteen fixed colors", () => {
  /** Distance in OKLab: how different two colors look. */
  const apart = (a: string, b: string) => {
    const lab = (hex: string) => {
      const [r = 0, g = 0, bl = 0] = [1, 3, 5].map((at) => {
        const c = parseInt(hex.slice(at, at + 2), 16) / 255;
        return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
      });
      const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * bl);
      const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * bl);
      const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * bl);
      return [
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s,
      ];
    };
    const [x, y] = [lab(a), lab(b)];
    return Math.hypot(...x.map((value, at) => value - (y[at] ?? 0)));
  };

  // What the swatches show (the light header), the notes themselves, and the edge that marks a
  // row, in either theme.
  it.each([
    ["swatch", (c: FixedColor) => NOTE_TONES.light[c].header, 0.028],
    ["dark body", (c: FixedColor) => NOTE_TONES.dark[c].background, 0.022],
    ["light body", (c: FixedColor) => NOTE_TONES.light[c].background, 0.022],
    // An edge is a mark a few pixels wide on a surface that is not the note: small colored marks
    // need about twice the distance of a surface to be told apart.
    ["light edge", (c: FixedColor) => NOTE_TONES.light[c].edge, 0.045],
    ["dark edge", (c: FixedColor) => NOTE_TONES.dark[c].edge, 0.045],
  ] as const)("are told apart by their %s", (_what, of, minimum) => {
    const close: string[] = [];
    NOTE_COLORS.forEach((a, at) => {
      for (const b of NOTE_COLORS.slice(at + 1)) {
        // The eight of ADR 0001 stay as they are.
        if (at < 8 && NOTE_COLORS.indexOf(b) < 8) continue;
        const distance = apart(of(a), of(b));
        if (distance < minimum) close.push(`${a}/${b}: ${distance.toFixed(3)}`);
      }
    });
    expect(close).toEqual([]);
  });
});
