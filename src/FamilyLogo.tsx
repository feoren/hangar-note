// The logos of Hangar Note's sister apps in their own colors, each on its dark tile, read from the
// bundled files (NOTICE.md beside each). One drawing for every place: Hangar Drive's sign in the
// title area, the project folders in the sidebar and the Hangar family in the settings (ADR 0013).

import hangarSvg from "./assets/hangar/hangar.svg?raw";
import hangarBackupSvg from "./assets/hangar-backup/hangar-backup.svg?raw";
import hangarDriveSvg from "./assets/hangar-drive/hangar-drive.svg?raw";
import type { FamilyApp } from "./api";

interface Shape {
  kind: "rect" | "path";
  attributes: Readonly<Record<string, string>>;
}

/** A logo's shapes with their own attributes, read from its file. */
export function shapesOf(svg: string): Shape[] {
  return [...svg.matchAll(/<(rect|path)\s([^>]*?)\/>/g)].map((match) => ({
    kind: match[1] === "rect" ? "rect" : "path",
    attributes: Object.fromEntries(
      [...(match[2] ?? "").matchAll(/([a-z-]+)="([^"]*)"/g)].map((pair) => [
        pair[1] ?? "",
        pair[2] ?? "",
      ]),
    ),
  }));
}

const SHAPES: Readonly<Record<FamilyApp, Shape[]>> = {
  hangar: shapesOf(hangarSvg),
  "hangar-drive": shapesOf(hangarDriveSvg),
  "hangar-backup": shapesOf(hangarBackupSvg),
};

/**
 * The logo of `app` at `size` px. With `label` it is an image of that name (for a screen reader
 * and as a tooltip), else decoration beside a name that says it already.
 */
export function FamilyLogo({
  app,
  size,
  label,
  className = "family-logo",
}: {
  app: FamilyApp;
  size: number;
  label?: string;
  className?: string;
}) {
  const drawing = (
    <svg
      className={className}
      width={size}
      height={size}
      viewBox="0 0 256 256"
      aria-hidden="true"
      focusable="false"
    >
      {SHAPES[app].map((shape, index) => {
        const a = shape.attributes;
        return shape.kind === "rect" ? (
          <rect key={index} width={a.width} height={a.height} rx={a.rx} fill={a.fill} />
        ) : (
          <path
            key={index}
            d={a.d}
            fill={a.fill}
            fillRule={a["fill-rule"] === "evenodd" ? "evenodd" : undefined}
          />
        );
      })}
    </svg>
  );
  if (label === undefined) return drawing;
  return (
    <span className={`${className}-wrap`} role="img" aria-label={label} title={label}>
      {drawing}
    </span>
  );
}
