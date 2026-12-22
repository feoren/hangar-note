import { existsSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { NOTE_FONT_GROUPS, SHIPPED_FONTS } from "./noteFonts";
import config from "../vite.config";

const source = (file: string) => readFileSync(join(import.meta.dirname, file), "utf8");
const faces = source("noteFonts.css");
const files = Array.from(faces.matchAll(/url\("([^"]+)"\)/g), (match) => match[1] ?? "");

describe("the fonts of the notes (ADR 0042)", () => {
  it("offers at most twelve, the system's among them", () => {
    const offered = NOTE_FONT_GROUPS.flatMap(({ fonts }) => [...fonts]);
    expect(offered).toEqual(["system", ...offered.slice(1)]);
    expect(offered.length).toBeLessThanOrEqual(12);
    expect(offered.slice(1).sort()).toEqual(Object.keys(SHIPPED_FONTS).sort());
  });

  it("declares a face and a style rule for each shipped one", () => {
    const styles = source("styles.css");
    for (const [font, { family }] of Object.entries(SHIPPED_FONTS)) {
      expect(faces, family).toContain(`font-family: "${family}";`);
      expect(styles).toContain(`:root[data-note-font="${font}"] {\n  --note-family: "${family}";`);
    }
  });

  // A character the font lacks (Greek, Cyrillic) comes from the same stand-in in a note and in
  // the settings' sample, never from the browser's own default.
  it("ends a note and its sample in the same fallback chain", () => {
    const styles = source("styles.css");
    expect(styles).toMatch(/--note-fallback: [^;]*"Segoe UI", system-ui, sans-serif;/);
    expect(styles).toContain("font-family: var(--note-family), var(--note-fallback);");
    expect(source("NoteFontFields.tsx")).toContain(
      '`"${SHIPPED_FONTS[value].family}", var(--note-fallback)`',
    );
  });

  it("takes every file from a Fontsource package, never from the network", () => {
    expect(files.length).toBeGreaterThan(0);
    for (const file of files) {
      expect(file).toMatch(/^@fontsource(-variable)?\/[a-z-]+\/files\/[a-z0-9-]+\.woff2$/);
      const path = join(import.meta.dirname, "..", "node_modules", file);
      expect(existsSync(path), file).toBe(true);
      expect(statSync(path).size).toBeGreaterThan(0);
    }
  });

  // The content policy allows fonts from the app alone (font-src 'self'): a small one that the
  // build turned into a data: URL would not load.
  it("never lets the build inline a font", () => {
    const limit = config.build?.assetsInlineLimit;
    if (typeof limit !== "function") throw new Error("assetsInlineLimit must decide per file");
    for (const file of files) expect(limit(file, Buffer.alloc(1))).toBe(false);
  });
});
