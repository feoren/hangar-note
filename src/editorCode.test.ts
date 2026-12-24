import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { beforeAll, describe, expect, it } from "vitest";

import { codeColors, MAX_CODE } from "./editorCode";

const parser = markdown({ base: markdownLanguage, extensions: [codeColors] }).language.parser;
const fence = (info: string, code: string) => `\`\`\`${info}\n${code}\n\`\`\`\n`;
/** The name of the node at the first `7` of the text. */
const nodeAtSeven = (text: string) => parser.parse(text).resolveInner(text.indexOf("7"), 1).name;

describe("code in a fence", () => {
  beforeAll(async () => {
    for (const name of ["JSON", "Textile"]) {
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

  it("stays plain for a language that blocks even when short", () => {
    expect(nodeAtSeven(fence("textile", "7"))).toBe("CodeText");
  });
});
