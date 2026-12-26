// @vitest-environment node
// The rules of the list's pictures (ADR 0080) that no rendered test can see, as there is no layout.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const read = (name: string) =>
  readFileSync(join(import.meta.dirname, name), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const styles = read("styles.css");
const density = read("density.css");

const rules = (css: string) =>
  [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selector, body]) => ({
    selector: (selector ?? "").trim().replace(/\s+/g, " "),
    body: body ?? "",
  }));

const of = (css: string, selector: string) =>
  rules(css).filter((rule) => rule.selector === selector);

describe("the pictures of the list", () => {
  it("keeps compact rows with a picture apart, and only those", () => {
    const [rule] = of(
      density,
      ':root[data-density="compact"] .note-row.has-picture:not(.one-line)',
    );
    expect(rule?.body).toContain("min-height: 48px");
    expect(styles).not.toMatch(/has-picture[^{}]*\{[^{}]*min-height: 48px/);
  });

  it("paints a ground only behind a picture that is there, light in both schemes", () => {
    for (const { selector, body } of rules(styles)) {
      if (/\.(note|card)-picture(,|$)/.test(selector)) expect(body).not.toContain("background");
    }
    const [ground] = of(styles, ".note-picture:has(> img), .card-picture:has(> img)");
    expect(ground?.body).toMatch(/background: #[ef][0-9a-f]{5};/);
  });

  it("keeps a progress from taking a third line in a row with a picture", () => {
    const [bar] = of(styles, ".note-row.has-picture .note-progress-bar");
    expect(bar?.body).toContain("display: none");
  });

  it("puts the time that does not fit beside the title into the row's own height", () => {
    const [meta] = of(styles, ".note-row.has-picture:not(.one-line) .note-row-meta");
    expect(meta?.body).toContain("height: 14px");
    const [head] = of(styles, ".note-row.has-picture:not(.one-line) .note-row-head");
    expect(head?.body).toContain("row-gap: 0");
    const [row] = of(styles, ".note-row.has-picture:not(.one-line)");
    expect(row?.body).toContain("padding-block: 2px");
    expect(row?.body).toContain("justify-content: center");
  });

  it("sets a card's picture on the card's own padding in every spacing", () => {
    const [picture] = of(styles, ".card-picture");
    expect(picture?.body).toContain("var(--d-card-pad-y, 16px)");
    expect(picture?.body).toContain("var(--d-card-pad-x, 16px)");
    expect(of(styles, ".card h2:has(+ .card-picture)")).toHaveLength(1);
    for (const name of ["compact", "airy"]) {
      const [block] = of(density, `:root[data-density="${name}"]`);
      expect(block?.body).toContain("--d-card-pad-x:");
      expect(block?.body).toContain("--d-card-pad-y:");
    }
  });
});
