---
title: "ADR 0042: Fonts for notes and a text size changed with wheel and keys"
type: decision
status: accepted
superseded_by:
tags: [ui, editor, fonts, settings, shortcuts, accessibility]
sources: []
created: 2026-12-22
updated: 2026-12-22
---

# ADR 0042: Fonts for notes and a text size changed with wheel and keys

## Context
The owner wants to change the size of a note's text with the mouse wheel and from the keyboard, and
to choose the notes' font in the settings, JetBrains Mono among them.

## Options for the wheel

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| Ctrl and the wheel (chosen) | known from every browser and editor | needs a second hand |
| The wheel alone | one hand | a long note could no longer be scrolled |

## Options for the fonts

| Option | Advantage | Disadvantage |
| --- | --- | --- |
| A short list of fonts shipped with the app (chosen) | the same on every computer, works offline, every font tried with notes | a larger installer |
| Every font installed in Windows | any choice | hundreds of entries, many unusable for text, needs a list from the system |
| Fonts loaded from the web | small installer | a request to a third party, blocked by the app's content policy |

## Decision
- **Text size:** Ctrl+wheel over a note, Ctrl+Plus, Ctrl+Minus and Ctrl+0 for the normal size (Cmd
  on macOS). From 70 to 250 percent in fixed steps. One size for all notes, in the notes area and in
  sticky notes, kept over a restart. Only the note's text and its line numbers change, never the
  buttons around it; lists, cards and print keep their size. The new size shows for a moment.
- **Font:** a choice in the settings, each font drawn in itself with a sample. It applies to the
  text of all notes: editor, preview, sticky notes, cards and print. Code stays in a fixed-width
  font. The default stays the system's font.
- **Fonts:** from the Fontsource packages (npm, files unchanged), under the SIL Open Font License
  1.1, which allows shipping them with any program; their license texts go into
  `THIRD_PARTY_NOTICES.md`. A character a font lacks comes from the system's font.
- **Stored** in `settings.json` as two new fields that older builds ignore; an unknown value reads as
  the default.

## As built

- **Steps:** 70, 80, 90, 100, 110, 125, 150, 175, 200, 225, 250 percent (`TEXT_SIZES` in
  `settings.rs` and `textSize.ts`). One mouse notch is one step; smaller wheel events add up to 50 px
  for one. Never the WebView's own zoom.
- **Keys:** matched by the character (`+`, `=` except on Shift+0, `-`, `0`) and the number pad; never
  with Alt, so AltGr stays free.
- **What scales:** the editors (14 px in the hangar look and sticky notes, 15 px otherwise), their
  line numbers and checkboxes, and the preview (15 px). In a window up to 360 px wide the line
  numbers stop at 20 px, or four digits would leave no room for the text.
- **Storage:** `noteFont` and `textSize` in `settings.json`. The size has the command
  `set_note_text_size` (notes area and both kinds of sticky note): every window gets it at once, the
  file is written 500 ms after the last step, on any other settings write and when the app ends.
- **Fonts (10 choices):** system; Inter, Atkinson Hyperlegible Next, IBM Plex Sans (readable);
  Literata, Lora (book); JetBrains Mono, Fira Code (fixed width, ligatures off, code in them too);
  Caveat (size-adjust 125 %), Kalam (handwriting). Inter runs without contextual alternates (`no-contextual`), or it would draw "->" as an arrow.
  Fira Code, Caveat and Kalam have no italic: the
  browser slants them.
- **Files:** 53 woff2 files of the subsets latin, latin-ext, greek and cyrillic where a family has
  them, 1,667,280 bytes in all, declared in `src/noteFonts.css` and loaded by the browser only when
  text uses them. Vite never inlines a font (`assetsInlineLimit`), since the content policy allows
  fonts from the app alone. Greek is missing in Atkinson, Lora, Caveat and Kalam, Cyrillic in
  Atkinson and Kalam: there the system's font stands in.

