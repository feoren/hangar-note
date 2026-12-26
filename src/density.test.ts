// @vitest-environment node
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

import { densityOf } from "./density";

const read = (name: string) => readFileSync(join(import.meta.dirname, name), "utf8");
const styles = read("styles.css");
const density = read("density.css").replace(/\/\*[\s\S]*?\*\//g, "");

/** The properties each rule of density.css sets, by its selector. */
const rules = [...density.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selector, body]) => ({
  selector: (selector ?? "").trim(),
  values: new Map(
    [...(body ?? "").matchAll(/(--[a-z-]+):\s*([^;]+);/g)].map(([, name, value]) => [
      name ?? "",
      value ?? "",
    ]),
  ),
}));
const block = (name: string) =>
  rules.find(({ selector }) => selector === `:root[data-density="${name}"]`)?.values ??
  new Map<string, string>();

/** The heights of what a mouse aims at. */
const TARGETS = [
  "--d-nav-item",
  "--d-nav-section",
  "--d-pill",
  "--d-color",
  "--d-row",
  "--d-row-hangar",
  "--d-row-one",
  "--d-row-shared",
  "--d-head",
  "--d-card-task",
];

describe("spacing (ADR 0081)", () => {
  it("reads an unknown choice as normal", () => {
    expect(densityOf("airy")).toBe("airy");
    expect(densityOf(undefined)).toBe("normal");
    expect(densityOf("huge")).toBe("normal");
  });

  it("sets nothing for normal, so it looks as without a choice", () => {
    for (const part of rules.flatMap(({ selector }) => selector.split(","))) {
      expect(part.trim()).toMatch(/^:root\[data-density="(compact|airy)"\]/);
    }
    // Every size has its own value in styles.css, which normal therefore keeps.
    expect(styles).not.toMatch(/var\(--d-[a-z-]+\)/);
  });

  it("changes the same sizes both ways, each one used", () => {
    const names = [...block("compact").keys()].sort();
    expect([...block("airy").keys()].sort()).toEqual(names);
    for (const name of names.filter((each) => each.startsWith("--d-"))) {
      expect(styles, name).toContain(`var(${name},`);
    }
    const used = [...styles.matchAll(/var\((--d-[a-z-]+),/g)].map(([, name]) => name ?? "");
    expect([...new Set(used)].filter((name) => !names.includes(name))).toEqual([]);
  });

  it("keeps every target at least 24 px in compact", () => {
    for (const name of TARGETS) {
      expect(Number.parseInt(block("compact").get(name) ?? "", 10), name).toBeGreaterThanOrEqual(
        24,
      );
    }
  });
});
