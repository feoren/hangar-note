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
import { CODE_INKS, CODE_TINT } from "./codeColors";
import { contrastRatio, hslToHex, NOTE_COLORS, noteTone, type NoteColor } from "./colors";

/** The `#rrggbb` tokens of a mode's block in styles.css. */
function block(mode: "light" | "dark"): Record<string, string> {
  const css = readFileSync(join(import.meta.dirname, "styles.css"), "utf8");
  const start = css.indexOf(mode === "dark" ? ":root {" : ':root[data-theme="light"] {');
  return Object.fromEntries(
    Array.from(
      css.slice(start, css.indexOf("}", start)).matchAll(/(--[\w-]+):\s*(#[0-9a-f]{6}|\d+%)\s*;/gi),
      (m) => [m[1] ?? "", m[2] ?? ""],
    ),
  );
}

/** CSS `color-mix(in srgb, a share%, b)` of two opaque colors. */
function blend(a: string, b: string, share: number): string {
  const channel = (hex: string, at: number) => parseInt(hex.slice(at, at + 2), 16);
  return `#${[1, 3, 5]
    .map((at) => Math.round((channel(a, at) * share + channel(b, at) * (100 - share)) / 100))
    .map((value) => value.toString(16).padStart(2, "0"))
    .join("")}`;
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
      // An open note in the calm tint (ADR 0057) stands on --bg with the set's own inks, its status
      // line on the blend that styles.css makes of --hover and --bg.
      const base = tokens["--bg"] ?? "";
      const ink = tokens["--text"] ?? "";
      const foot = blend(tokens["--hover"] ?? "", base, 60);
      for (const front of ["--text", "--muted"]) need(front, foot, text, "status line");
      need("--accent", foot, 4.5, "status line");
      const shadeOfNumbers = 100 - parseInt(tokens["--number-shade"] ?? "", 10);
      need("--muted", blend(base, "#000000", shadeOfNumbers), 4.5, "column of numbers");
      // The chat's area is as dark as that column, its box to decide is tinted with the accent.
      const chat = blend(base, "#000000", shadeOfNumbers);
      need("--text", chat, text, "chat");
      need("--muted", chat, 4.5, "chat");
      need("--accent", chat, 3, "chat");
      need("--text", blend(tokens["--accent"] ?? "", chat, 10), text, "chat, decision");
      const code = blend(ink, base, CODE_TINT);
      for (const front of ["--text", "--muted", "--accent"]) need(front, code, 4.5, "code block");
      for (const [name, each] of Object.entries(CODE_INKS)) {
        need(blend(tokens[each.token] ?? "", ink, each.share), code, 4.5, `code block (${name})`);
      }
      // The strongest selection a set draws, over the text's background.
      const picked = mode === "dark" ? blend("#5aa9ff", base, 30) : blend("#0969da", base, 22);
      need("--text", picked, 4.5, "selection");
      need("--accent", picked, 4, "selection");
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

  it("high contrast draws the edge of the chat's field at 3 : 1 on every note", () => {
    const share = parseInt(appearanceTokens("contrast", DEFAULT_ACCENT)["--field-edge"] ?? "", 10);
    const part = (hex: string, at: number) => parseInt(hex.slice(at, at + 2), 16);
    for (const color of [...NOTE_COLORS, ...OWN]) {
      const tone = noteTone(color, "dark");
      for (const ground of [tone.background, tone.header]) {
        const channel = (at: number) =>
          Math.round((part(tone.text, at) * share + part(ground, at) * (100 - share)) / 100)
            .toString(16)
            .padStart(2, "0");
        const edge = `#${channel(1)}${channel(3)}${channel(5)}`;
        expect(contrastRatio(edge, ground), color).toBeGreaterThanOrEqual(3);
        expect(contrastRatio(edge, tone.background), color).toBeGreaterThanOrEqual(3);
      }
    }
  });
});
