// The sections of the settings, in the order of their menu, and how the keys move in it.

import type { MessageKey } from "./i18n";

export type SettingsSection =
  "general" | "appearance" | "notes" | "colors" | "shortcuts" | "dictation" | "connections";

export const SECTION_NAMES: Readonly<Record<SettingsSection, MessageKey>> = {
  general: "settings.sectionGeneral",
  appearance: "settings.sectionAppearance",
  notes: "settings.sectionNotes",
  colors: "settings.sectionColors",
  shortcuts: "settings.sectionShortcuts",
  dictation: "dictation.title",
  connections: "settings.sectionConnections",
};

const ALL: readonly SettingsSection[] = [
  "general",
  "appearance",
  "notes",
  "colors",
  "shortcuts",
  "dictation",
  "connections",
];

let asked: SettingsSection | null = null;

/** The section the settings open with next (the command search asks for one). */
export function askSection(section: SettingsSection): void {
  asked = section;
}

export const askedSection = (): SettingsSection => asked ?? "general";

export function forgetAskedSection(): void {
  asked = null;
}

/** The sections with something in them: an older backend knows no key combinations. */
export function settingsSections(hasShortcuts: boolean): readonly SettingsSection[] {
  return hasShortcuts ? ALL : ALL.filter((section) => section !== "shortcuts");
}

/**
 * Where a key leads from `current`, `null` for a key that is none of the menu's. Both pairs of
 * arrows work, since the menu stands beside the content or, in a narrow window, above it.
 */
export function sectionForKey(
  sections: readonly SettingsSection[],
  current: SettingsSection,
  key: string,
): SettingsSection | null {
  const at = sections.indexOf(current);
  const step = (by: number) => sections[(at + by + sections.length) % sections.length] ?? null;
  switch (key) {
    case "ArrowDown":
    case "ArrowRight":
      return step(1);
    case "ArrowUp":
    case "ArrowLeft":
      return step(-1);
    case "Home":
      return sections[0] ?? null;
    case "End":
      return sections[sections.length - 1] ?? null;
    default:
      return null;
  }
}
