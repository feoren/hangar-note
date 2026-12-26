// A snap layout in miniature (ADR 0071): in a row and in a note's header with the note's own zone
// filled, in the View menu's place in the command search without one. After Hangar's
// src/LayoutGlyph.tsx (MIT, same owner).

import { useT } from "./i18n";
import { GLYPH_SIZE, glyphRects, placementText, type PanePlacement } from "./paneGlyph";
import { DEFAULT_RATIOS, type LayoutId, type Ratios } from "./snapLayouts";

/** The picture alone, for a control or a line that says the layout itself. */
export function LayoutPicture({
  layout,
  ratios = DEFAULT_RATIOS[layout],
  zone = null,
  scale = 1,
}: {
  layout: LayoutId;
  ratios?: Ratios;
  zone?: number | null;
  scale?: number;
}) {
  const { width, height } = GLYPH_SIZE;
  return (
    <svg
      width={width * scale}
      height={height * scale}
      viewBox={`0 0 ${String(width)} ${String(height)}`}
      aria-hidden="true"
      focusable="false"
    >
      {glyphRects(layout, ratios).map((rect, at) =>
        at === zone ? (
          <rect
            key={at}
            className="layout-glyph-own"
            x={rect.x}
            y={rect.y}
            width={rect.width}
            height={rect.height}
            rx={1}
          />
        ) : (
          // Inset by half the stroke, so the outline stays inside the zone's pixels.
          <rect
            key={at}
            className="layout-glyph-other"
            x={rect.x + 0.5}
            y={rect.y + 0.5}
            width={Math.max(0, rect.width - 1)}
            height={Math.max(0, rect.height - 1)}
            rx={1}
          />
        ),
      )}
    </svg>
  );
}

/** Where a note of the list shows among the notes side by side: shape and words, never color alone. */
export function LayoutGlyph({ placement }: { placement: PanePlacement }) {
  const text = placementText(useT(), placement);
  return (
    <span className="note-row-mark layout-glyph" role="img" aria-label={text} title={text}>
      <LayoutPicture layout={placement.layout} ratios={placement.ratios} zone={placement.zone} />
    </span>
  );
}
