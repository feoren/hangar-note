// When the introduction shows (ADR 0064): three short steps where the empty list would stand, only
// for a person who never used the app here. The core knows whether it still waits
// (`Settings::intro`); the notes on the disk, which may come from Hangar, have the last word.

export interface IntroInputs {
  /** The stored state: the introduction still waits. */
  waits: boolean;
  /** Skipped or done in this window, before the settings say so. */
  ended: boolean;
  /** Private notes can be written now. */
  writable: boolean;
  /** Private notes anywhere, `undefined` while that is not known. */
  notes: number | undefined;
  archived: number;
}

/** Whether the empty state shows it; `empty`: there is room for one, and a note can be created. */
export function introShown(inputs: IntroInputs, empty: boolean): boolean {
  return empty && inputs.waits && !inputs.ended && inputs.writable && inputs.notes === 0;
}

/** Whether notes say that the person knows the app, so it is stored as over. */
export function introOver(inputs: IntroInputs): boolean {
  if (!inputs.waits || inputs.ended || !inputs.writable) return false;
  return (inputs.notes ?? 0) > 0 || inputs.archived > 0;
}
