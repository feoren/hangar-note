// Hangar Drive's logo in the title area, beside the look switch in every look and, smaller, in
// every sticky note's header: whether the notes are on the person's server (ADR 0006). Three dots
// run into the logo while notes are on their way (the backend counts all scopes, not only the
// listed ones), a check pops up once when the last one arrives, a quiet clock waits for a step in
// Hangar Drive or for Hangar Drive to resume, and an orange "!" asks for a look there (also for a
// note in a conflict). Without Hangar Drive there is no sign. Only a display: a click or Enter
// opens a small bubble with the sentence, Escape or leaving it closes it. Hangar Note never
// starts or steers Hangar Drive.

import { useEffect, useId, useState } from "react";

import logoSvg from "./assets/hangar-drive/hangar-drive.svg?raw";
import { formatCount } from "./cursorStats";
import type { DriveSyncView } from "./api";
import {
  DRIVE_SIGN_NAMES,
  driveSign,
  driveSyncText,
  useDriveSync,
  type DriveSign as Sign,
} from "./driveSync";
import { relativeTime } from "./format";
import { pluralKey, useT, type Language, type PluralKey, type Translate } from "./i18n";

interface Shape {
  kind: "rect" | "path";
  attributes: Readonly<Record<string, string>>;
}

/** The logo's shapes with their own attributes, read from the bundled file (NOTICE.md there). */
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

const SHAPES = shapesOf(logoSvg);

/** How often the "last synced" time in an open bubble moves on. */
const TIME_REFRESH_MS = 30_000;

/** Hangar Drive's logo in its own colors: the folded D on its dark tile. Decorative. */
function HangarDriveLogo({ size }: { size: number }) {
  return (
    <svg
      className="hangar-drive-logo"
      width={size}
      height={size}
      viewBox="0 0 256 256"
      aria-hidden="true"
    >
      {SHAPES.map((shape, index) => {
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
}

/** The small sign on the logo's corner, drawn in an 8 px circle; none while syncing. */
function Badge({ sign }: { sign: Exclude<Sign, "syncing"> }) {
  return (
    <span className={`drive-badge ${sign}`} aria-hidden="true">
      <svg
        viewBox="0 0 8 8"
        width="8"
        height="8"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.4"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        {sign === "synced" && <path d="M2.2 4.2l1.2 1.1 2.4-2.6" />}
        {sign === "quiet" && <path d="M4 2.2V4l1.2.8" />}
        {sign === "problem" && <path d="M4 2v2.2M4 5.9v.01" />}
      </svg>
    </span>
  );
}

/** The three dots that run into the logo while notes are on their way. Decorative. */
function Flow() {
  return (
    <svg className="drive-flow" viewBox="0 0 12 6" width="12" height="6" aria-hidden="true">
      <circle className="drive-flow-dot" cx="1" cy="3" r="1.2" />
      <circle className="drive-flow-dot" cx="1" cy="3" r="1.2" />
      <circle className="drive-flow-dot" cx="1" cy="3" r="1.2" />
    </svg>
  );
}

/**
 * What the bubble says: while the notes sync, how many are in a conflict, else how many are on
 * their way, else that Hangar Drive is paused or offline (in the order of `driveSign`); otherwise
 * the state's sentence. Below it when Hangar Drive last finished a sync, while the notes sync.
 * `null` without Hangar Drive.
 */
export function driveSignBubble(
  view: DriveSyncView,
  t: Translate,
  language: Language,
  now: number,
): { text: string; when: string | null } | null {
  const sentence = driveSyncText(view);
  if (sentence === null) return null;
  const counted = (base: PluralKey, count: number) =>
    t(pluralKey(language, base, count), { count: formatCount(count, language) });
  let text = t(sentence);
  if (view.phase === "active") {
    if (view.conflicts > 0) text = counted("drive.conflicts", view.conflicts);
    else if (view.pending > 0) text = counted("drive.pending", view.pending);
    else if (view.paused > 0) text = t("drive.paused");
  }
  const when =
    view.phase === "active" && view.lastSyncMs !== undefined
      ? t("drive.lastSync", { time: relativeTime(view.lastSyncMs, now, language) })
      : null;
  return { text, when };
}

/**
 * The sign as an icon button. `compact`: the smaller one in a sticky note's header. `language`
 * formats the count and the time.
 */
export function DriveSign({
  language,
  compact = false,
}: {
  language: Language;
  compact?: boolean;
}) {
  const t = useT();
  const view = useDriveSync();
  const sign = driveSign(view);
  const id = useId();
  const [open, setOpen] = useState(false);
  const [now, setNow] = useState(() => Date.now());
  // The check pops up once when the last note arrives, not when a window opens on "synced".
  const [shown, setShown] = useState(sign);
  const [settling, setSettling] = useState(false);
  if (shown !== sign) {
    setShown(sign);
    setSettling(shown === "syncing" && sign === "synced");
    if (sign === null) setOpen(false);
  }

  useEffect(() => {
    if (!open) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, TIME_REFRESH_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [open]);

  const bubble = driveSignBubble(view, t, language, now);
  if (sign === null || bubble === null) return null;
  const name = t(DRIVE_SIGN_NAMES[sign]);
  const classes = ["drive-sign", "icon-button", compact ? "compact" : "", settling ? "settle" : ""]
    .filter(Boolean)
    .join(" ");
  return (
    <span className="drive-sign-wrap">
      <button
        type="button"
        className={classes}
        data-sign={sign}
        aria-label={name}
        title={name}
        aria-expanded={open}
        aria-describedby={id}
        onClick={() => {
          setNow(Date.now());
          setOpen((was) => !was);
        }}
        onBlur={() => {
          setOpen(false);
        }}
        onKeyDown={(event) => {
          if (event.key === "Escape" && open) {
            event.preventDefault();
            event.stopPropagation();
            setOpen(false);
          }
        }}
      >
        {sign === "syncing" && <Flow />}
        <span className="drive-logo">
          <HangarDriveLogo size={compact ? 14 : 16} />
          {sign !== "syncing" && (
            <span
              className="drive-badge-slot"
              onAnimationEnd={() => {
                setSettling(false);
              }}
            >
              <Badge sign={sign} />
            </span>
          )}
        </span>
      </button>
      <span id={id} className={open ? "drive-bubble open" : "drive-bubble"} role="note">
        <span className="drive-bubble-text">{bubble.text}</span>
        {bubble.when !== null && <span className="drive-bubble-when">{bubble.when}</span>}
      </span>
    </span>
  );
}
