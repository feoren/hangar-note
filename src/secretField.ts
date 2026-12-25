// The attributes of every field that takes something of the locked notes (ADR 0053): a code, a
// title, a search. The same as the editor's own (editorSecret.ts), as React names them.

/** Nothing suggests, learns, corrects or translates what is typed into it. */
export const SECRET_FIELD = {
  autoComplete: "off",
  autoCorrect: "off",
  autoCapitalize: "off",
  spellCheck: false,
  translate: "no",
  writingsuggestions: "false",
} as const;
