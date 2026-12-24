import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import {
  accentOf,
  ACCENTS,
  appearanceMode,
  appearancePair,
  APPEARANCES,
  appearanceTokens,
  DEFAULT_ACCENT,
} from "./appearance";
import { contrastRatio, hslToHex, NOTE_COLORS, noteTone, type NoteColor } from "./colors";

/** The `#rrggbb` tokens of a mode's block in styles.css. */
function block(mode: "light" | "dark"): Record<string, string> {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const start = css.indexOf(mode === "dark" ? ":root {" : ':root[data-theme="light"] {');
  return Object.fromEntries(
    Array.from(
      css.slice(start, css.indexOf("}", start)).matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6})\s*;/gi),
      (m) => [m[1] ?? "", m[2] ?? ""],
    ),
  );
}

const SURFACES = ["--bg", "--panel", "--panel-raised", "--hover", "--selected", "--table"] as const;
const OWN: NoteColor[] = Array.from({ length: 24 }, (_, i) => hslToHex(i * 15, 1, 0.55));

describe("the color sets", () => {
  it.each(["light", "dark"] as const)("%s repeats its block of styles.css", (mode) => {
    const css = block(mode);
    for (const [name, value] of Object.entries(appearanceTokens(mode, DEFAULT_ACCENT))) {
      expect(value, name).toBe(css[name]);
    }
  });

  it("read an unknown set, or one of the other mode, as the plain one", () => {
    expect(appearancePair({})).toEqual({ light: "light", dark: "dark" });
    expect(appearancePair({ lightAppearance: "plum", darkAppearance: "fog" })).toEqual({
      light: "light",
      dark: "dark",
    });
    expect(appearancePair({ lightAppearance: "sage", darkAppearance: "ocean" })).toEqual({
      light: "sage",
      dark: "ocean",
    });
    expect(accentOf({})).toBe("orange");
    expect(accentOf({ accent: "pink" })).toBe("pink");
  });

  it.each(APPEARANCES.flatMap((each) => ACCENTS.map((accent) => [each, accent] as const)))(
    "%s with %s keeps its contrasts",
    (appearance, accent) => {
      const mode = appearanceMode(appearance);
      const tokens = { ...block(mode), ...appearanceTokens(appearance, accent) };
      const strong = appearance === "contrast";
      const text = strong ? 7 : 4.5;
      const misses: string[] = [];
      const need = (front: string, back: string, minimum: number, on = back) => {
        const color = tokens[front] ?? front;
        const ratio = contrastRatio(color, tokens[back] ?? back);
        if (ratio < minimum)
          misses.push(`${front} on ${on}: ${ratio.toFixed(2)} < ${String(minimum)}`);
      };
      for (const surface of SURFACES) {
        for (const ink of ["--text", "--muted"]) need(ink, surface, text);
        for (const mark of ["--accent", "--drive", "--warn"]) need(mark, surface, 3);
      }
      for (const surface of ["--bg", "--panel", "--panel-raised", "--table"]) {
        need("--accent", surface, text);
        need("--error", surface, text);
        need("--danger", surface, text);
        need("--ok", surface, 3);
      }
      for (const fill of ["--primary", "--primary-hover"]) need("--on-primary", fill, text);
      need("--on-drive", "--drive", 4.5);
      need("--on-warn", "--warn", 4.5);
      need("--panel", "--muted", 4.5);
      if (strong) need("--border", "--panel", 4.5);
      // The chosen accent also marks links and ticked boxes on every note.
      for (const color of [...NOTE_COLORS, ...OWN]) {
        const tone = noteTone(color, mode);
        need("--accent", tone.background, 4.5, `${color} note`);
        for (const mark of ["--accent", "--drive", "--warn", "--muted"]) {
          need(mark, tone.header, 3, `${color} header`);
        }
        // styles.css mixes the edge with that much black.
        const shade = 1 - parseInt(tokens["--edge-shade"] ?? "0", 10) / 100;
        const edge = tone.edge.replace(/[0-9a-f]{2}/gi, (part) =>
          Math.round(parseInt(part, 16) * shade)
            .toString(16)
            .padStart(2, "0"),
        );
        for (const surface of SURFACES) need(edge, surface, 3, `${surface} (${color} edge)`);
      }
      expect(misses).toEqual([]);
    },
  );
});
