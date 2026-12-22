// The fonts a note can be shown in (ADR 0042): the system's, and the shipped ones whose faces
// noteFonts.css declares. The names are the fonts' own and are not translated; the same values as
// `NoteFont` of the core (settings.rs).

import type { NoteFont } from "./api";

export const NOTE_FONT_GROUPS = [
  { group: "readable", fonts: ["system", "inter", "atkinson-hyperlegible", "ibm-plex-sans"] },
  { group: "book", fonts: ["literata", "lora"] },
  { group: "mono", fonts: ["jetbrains-mono", "fira-code"] },
  { group: "hand", fonts: ["caveat", "kalam"] },
] as const satisfies readonly { group: string; fonts: readonly NoteFont[] }[];

export const SHIPPED_FONTS: Record<
  Exclude<NoteFont, "system">,
  { name: string; family: string }
> = {
  inter: { name: "Inter", family: "Note Inter" },
  "atkinson-hyperlegible": { name: "Atkinson Hyperlegible", family: "Note Atkinson" },
  "ibm-plex-sans": { name: "IBM Plex Sans", family: "Note IBM Plex Sans" },
  literata: { name: "Literata", family: "Note Literata" },
  lora: { name: "Lora", family: "Note Lora" },
  "jetbrains-mono": { name: "JetBrains Mono", family: "Note JetBrains Mono" },
  "fira-code": { name: "Fira Code", family: "Note Fira Code" },
  caveat: { name: "Caveat", family: "Note Caveat" },
  kalam: { name: "Kalam", family: "Note Kalam" },
};

function isShipped(value: unknown): value is Exclude<NoteFont, "system"> {
  return typeof value === "string" && Object.hasOwn(SHIPPED_FONTS, value);
}

/** `value` as a font this build ships, else `null` (the system's font). */
export function shippedFont(value: unknown): Exclude<NoteFont, "system"> | null {
  return isShipped(value) ? value : null;
}
