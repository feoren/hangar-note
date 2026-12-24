// Colors for the code in a fence, with a brake. The bundled language parsers were written for
// files: several block for seconds on a few ten KiB of odd input, some run out of memory. A long
// block is therefore shown without colors; its text is as it was.

import { LanguageDescription, ParseContext } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { parseMixed } from "@lezer/common";

/** Longest block that gets colors. */
export const MAX_CODE = 4 * 1024;
/** These block for seconds well below that. */
export const SLOW_CODE: ReadonlySet<string> = new Set([
  "Erlang",
  "Mathematica",
  "Textile",
  "TiddlyWiki",
]);

/** In place of the `codeLanguages` of `markdown()`, which cannot see how long a block is. */
export const codeColors = {
  wrap: parseMixed((node, input) => {
    if (node.name !== "FencedCode" || node.to - node.from > MAX_CODE) return null;
    const info = node.node.getChild("CodeInfo");
    const name = info && /\S*/.exec(input.read(info.from, info.to))?.[0];
    const found = name ? LanguageDescription.matchLanguageName(languages, name, true) : null;
    if (!found || SLOW_CODE.has(found.name)) return null;
    return {
      // Loaded on first use; until then the block is skipped and parsed again.
      parser: found.support?.language.parser ?? ParseContext.getSkippingParser(found.load()),
      overlay: (child) => child.name === "CodeText",
      bracketed: true,
    };
  }),
};
