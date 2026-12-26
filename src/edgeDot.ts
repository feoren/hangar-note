/** The color dot of the open note, in the note's edge tone (styles.css draws the dot). */
export function edgeDot(edge: string): Record<string, string> {
  return { "--dot": `color-mix(in srgb, #000 var(--edge-shade), ${edge})` };
}
