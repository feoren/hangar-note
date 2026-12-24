import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { beforeAll, describe, expect, it } from "vitest";

import { codeColors, MAX_CODE, SLOW_CODE } from "./editorCode";

const parser = markdown({ base: markdownLanguage, extensions: [codeColors] }).language.parser;
const fence = (info: string, code: string) => `\`\`\`${info}\n${code}\n\`\`\`\n`;
/** The name of the node at the first `7` of the text. */
const nodeAtSeven = (text: string) => parser.parse(text).resolveInner(text.indexOf("7"), 1).name;

describe("code in a fence", () => {
  beforeAll(async () => {
    for (const name of ["JSON", "Textile", "Mathematica", "Erlang"]) {
      await LanguageDescription.matchLanguageName(languages, name)?.load();
    }
  });

  it("is read by its own language", () => {
    expect(nodeAtSeven(fence("json", "[7]"))).toBe("Number");
  });

  it("stays plain above the limit, where a parser may block for seconds", () => {
    const code = `[7${",1".repeat(MAX_CODE / 2)}]`;
    expect(nodeAtSeven(fence("json", code))).toBe("CodeText");
  });

  it.each(["textile", "mathematica", "erlang"])(
    "stays plain in %s, which blocks even when short",
    (info) => {
      expect(nodeAtSeven(fence(info, "7"))).toBe("CodeText");
    },
  );
});

// So that a language that comes with an update and blocks is noticed. The limit is far above what
// the slowest one takes, to hold on a loaded machine.
describe("every language that gets colors", () => {
  it("reads the longest block of odd input in time", async () => {
    const slow: string[] = [];
    for (const language of languages) {
      if (SLOW_CODE.has(language.name)) continue;
      const support = await language.load();
      for (const unit of ["_", "-", "*", "/", "<"]) {
        const start = performance.now();
        support.language.parser.parse(unit.repeat(MAX_CODE));
        const took = performance.now() - start;
        if (took > 8000) slow.push(`${language.name} ${unit} ${took.toFixed(0)} ms`);
      }
    }
    expect(slow).toEqual([]);
  }, 600_000);
});
