// The size of the notes' text (ADR 0042), in percent: fixed steps, one for all notes. The same
// steps as `TEXT_SIZES` of the core (settings.rs), which refuses any other value.

import type { Language } from "./i18n";

export const TEXT_SIZES: readonly number[] = [70, 80, 90, 100, 110, 125, 150, 175, 200, 225, 250];
export const TEXT_SIZE_DEFAULT = 100;

/** The step above (`1`) or below (`-1`) `size`; the first and the last step stay. */
export function stepSize(size: number, direction: 1 | -1): number {
  const next =
    direction === 1
      ? TEXT_SIZES.find((step) => step > size)
      : [...TEXT_SIZES].reverse().find((step) => step < size);
  return next ?? size;
}

/** The wheel's travel for one step, in pixels: less than one notch, more than a touchpad's jitter. */
const WHEEL_STEP = 50;
/** After this pause a new turn starts from nothing. */
const WHEEL_PAUSE_MS = 300;
/** A wheel that reports lines instead of pixels. */
const LINE_PIXELS = 33;

/**
 * Turns wheel events into steps: a mouse notch is one step, the many small events of a touchpad or
 * a fine wheel add up to one. Never more than a step per event.
 */
export function wheelSteps(): (deltaY: number, deltaMode: number, time: number) => 1 | -1 | 0 {
  let travelled = 0;
  let last = 0;
  return (deltaY, deltaMode, time) => {
    const delta = deltaMode === 0 ? deltaY : deltaY * LINE_PIXELS;
    if (time - last > WHEEL_PAUSE_MS || Math.sign(delta) !== Math.sign(travelled)) travelled = 0;
    last = time;
    travelled += delta;
    if (Math.abs(travelled) < WHEEL_STEP) return 0;
    travelled = 0;
    // Turning away from oneself (negative) enlarges, as in browsers and editors.
    return delta < 0 ? 1 : -1;
  };
}

/** The size as `language` writes a percentage ("150 %" in German, "%150" in Turkish). */
export function formatTextSize(size: number, language: Language): string {
  return new Intl.NumberFormat(language, { style: "percent" }).format(size / 100);
}
