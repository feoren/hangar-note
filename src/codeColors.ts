// The colors of code in a note's fenced code blocks (ADR 0024). Each is one of the app's tokens
// (styles.css) mixed with the note's text color, so it keeps the hue of the token and the contrast
// of the text: codeColors.test.ts measures every ink against every note tone and the app's own
// surfaces, light and dark, at 4.5 : 1 at least, also on the code block's tint. Comments take the
// note's muted tone, names of functions its text in bold: few colors, all of them calm.

/** The kinds of code that get a color of their own. */
export type CodeInkName = "keyword" | "string" | "number" | "type";

export interface CodeInk {
  /** The token in styles.css that gives the hue. */
  token: "--accent" | "--ok" | "--error" | "--drive";
  /** Its share in percent; the rest is the note's text color. */
  share: number;
}

export const CODE_INKS: Readonly<Record<CodeInkName, CodeInk>> = {
  keyword: { token: "--accent", share: 90 },
  string: { token: "--ok", share: 75 },
  number: { token: "--error", share: 70 },
  type: { token: "--drive", share: 80 },
};

/** How much of the note's text color tints a code block's background, in percent. */
export const CODE_TINT = 6;

/** The CSS color of an ink, resolved where the note's tones are set. */
export function codeInk(name: CodeInkName): string {
  const ink = CODE_INKS[name];
  return `color-mix(in srgb, var(${ink.token}) ${String(ink.share)}%, var(--note-text))`;
}

/** The background of a code block: the note's text color, faint, over the note. */
export function codeTint(): string {
  return `color-mix(in srgb, var(--note-text) ${String(CODE_TINT)}%, transparent)`;
}
