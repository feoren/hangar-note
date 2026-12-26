// CodeMirror measures its lines and blocks without their outer margins. A vertical margin on one
// puts every click and arrow key below it a little further off, until they reach the wrong line.
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";

import { describe, expect, it } from "vitest";

const SOURCE = import.meta.dirname;

/** Parts inside a line, whose height the line itself has: a margin there is measured. */
const WITHIN_A_LINE = [".cm-folded"];

interface Rule {
  selector: string;
  body: string;
}

/** The rules for the editor in a style sheet, or in a theme written in TypeScript. */
function rules(text: string): Rule[] {
  const plain = text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/^\s*\/\/.*$/gm, "");
  return Array.from(plain.matchAll(/([^{};]+)\{([^{}]*)\}/g), ([, selector = "", body = ""]) => ({
    selector: selector.replace(/[\s"':,]+$/, "").replace(/^[\s"',]+/, ""),
    body,
  })).filter(({ selector }) => selector.includes(".cm-"));
}

const isZero = (length: string | undefined) => length === undefined || /^-?0[a-z%]*$/.test(length);

/** Whether the declarations hold a margin above or below. */
function vertical(body: string): boolean {
  const found = body.matchAll(
    /margin(?:-?(top|bottom|block(?:-?(?:start|end))?|left|right|inline(?:-?(?:start|end))?))?"?\s*:\s*["'`]?([^;"'`\n]+)/gi,
  );
  return Array.from(found).some(([, side = "", value = ""]) => {
    if (/^(?:left|right|inline)/i.test(side)) return false;
    // Blanks within calc() part no values.
    const [top, , bottom] = value
      .trim()
      .replace(/\([^()]*(?:\([^()]*\)[^()]*)*\)/g, "()")
      .split(/[\s,]+/);
    return !isZero(top) || !isZero(bottom);
  });
}

const offending = (text: string) =>
  rules(text)
    .filter(({ selector }) => !WITHIN_A_LINE.some((part) => selector.endsWith(part)))
    .filter(({ body }) => vertical(body))
    .map(({ selector }) => selector);

describe("lines and blocks of the editor", () => {
  const files = readdirSync(SOURCE).filter(
    (name) => name === "styles.css" || (/\.tsx?$/.test(name) && !name.includes(".test.")),
  );

  it.each(files.filter((name) => readFileSync(path.join(SOURCE, name), "utf8").includes(".cm-")))(
    "have no vertical margin in %s",
    (name) => {
      expect(offending(readFileSync(path.join(SOURCE, name), "utf8"))).toEqual([]);
    },
  );

  it("are found when they have one", () => {
    expect(offending('".cm-a": { margin: "4px 0", color: "red" }')).toEqual([".cm-a"]);
    expect(offending('".cm-a": { marginTop: "4px" }')).toEqual([".cm-a"]);
    expect(offending(".x .cm-a { margin-block: 2px; }")).toEqual([".x .cm-a"]);
    expect(offending(".cm-a { margin: 0 0 1em; }")).toEqual([".cm-a"]);
    expect(offending(".cm-a { margin: 0 6px 0 0; margin-left: 2px; padding: 4px 0; }")).toEqual([]);
    expect(offending(".note { margin: 4px 0; }")).toEqual([]);
  });
});
