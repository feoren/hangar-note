// The drawings of the note symbols (ADR 0079), in the line style of icons.tsx: 16 px, the text
// color, round ends. Chosen to tell apart at list size by their outline alone.

import type { ReactNode } from "react";

import { useT } from "./i18n";
import { symbolName, symbolOf, type NoteSymbol } from "./symbols";

const DRAWINGS: Readonly<Record<NoteSymbol, ReactNode>> = {
  briefcase: (
    <>
      <rect x="2" y="5" width="12" height="8.5" rx="1.5" />
      <path d="M5.5 5V3.5h5V5M2 9h12" />
    </>
  ),
  chart: <path d="M2.5 2.5v11h11M5.5 11V8M8.5 11V4.5M11.5 11V6.5" />,
  code: <path d="M5 4.5 1.8 8 5 11.5M11 4.5 14.2 8 11 11.5M9.2 3 6.8 13" />,
  tool: (
    <path d="M10.2 2.3a3.5 3.5 0 0 0-3.4 4.5L2.5 11.1a1.7 1.7 0 0 0 2.4 2.4l4.3-4.3a3.5 3.5 0 0 0 4.5-4.3L11.5 7.1 9 6.9 8.9 4.5Z" />
  ),
  people: (
    <>
      <circle cx="6" cy="5" r="2.5" />
      <path d="M1.8 13.5c.3-2.6 2-4 4.2-4s3.9 1.4 4.2 4M10.5 2.8a2.5 2.5 0 0 1 0 4.4M12 9.8c1.3.6 2.1 1.9 2.3 3.7" />
    </>
  ),
  calendar: (
    <>
      <rect x="2" y="3" width="12" height="11" rx="1.5" />
      <path d="M2 6.5h12M5 1.8V4M11 1.8V4" />
    </>
  ),
  home: <path d="M2 7.5 8 2.5l6 5M3.5 6.500V13.500h9V6.500M6.5 13.5v-4h3v4" />,
  cart: (
    <>
      <path d="M1.5 2.500h2l1.7 8h7.3l1.5-5.500H4.2" />
      <path d="M6 13.5h.1M11.5 13.500h.1" />
    </>
  ),
  cup: (
    <path d="M2.5 6h9v3.500a4 4 0 0 1-4 4h-1a4 4 0 0 1-4-4ZM11.5 7h1a2 2 0 0 1 0 4h-1.2M5 1.8v1.700M8.5 1.8v1.7" />
  ),
  heart: (
    <path d="M8 13.5 3 8.700a3.2 3.2 0 0 1 0-4.6 3.3 3.3 0 0 1 5 .4 3.3 3.3 0 0 1 5-.4 3.2 3.2 0 0 1 0 4.600Z" />
  ),
  car: (
    <>
      <path d="M2 11.500V8.500L3.8 4.500h8.400L14 8.500v3ZM2 8.500h12M4 11.500v2M12 11.500v2" />
    </>
  ),
  plane: <path d="M14.5 1.5 1.5 6.8l5 2.2 2.2 5ZM6.5 9l8-7.5" />,
  star: <path d="m8 1.8 1.9 3.9 4.3.6-3.1 3 .7 4.300L8 11.6l-3.8 2 .7-4.3-3.1-3 4.3-.6Z" />,
  flag: <path d="M3.5 14.500v-13M3.5 2.500h9l-2 3 2 3h-9" />,
  bulb: (
    <path d="M5.8 10.500c-1.3-.9-2-2.2-2-3.700a4.2 4.2 0 0 1 8.4 0c0 1.5-.7 2.8-2 3.700v1.500H5.800ZM6.5 14.500h3" />
  ),
  question: (
    <>
      <circle cx="8" cy="8" r="6.3" />
      <path d="M6 6.2a2 2 0 1 1 2.8 1.800c-.6.3-.8.6-.8 1.3M8 11.600v.1" />
    </>
  ),
  alert: <path d="M8 2 14.8 13.500H1.200ZM8 6.500v3.200M8 11.600v.1" />,
  clock: (
    <>
      <circle cx="8" cy="8" r="6.3" />
      <path d="M8 4.500V8l2.5 1.5" />
    </>
  ),
  book: (
    <path d="M8 4C6.5 2.8 4.5 2.5 2 2.800v10c2.5-.3 4.5 0 6 1.2 1.5-1.2 3.5-1.5 6-1.200v-10C11.5 2.5 9.5 2.8 8 4v10" />
  ),
  money: (
    <>
      <rect x="1.5" y="4" width="13" height="8" rx="1.5" />
      <circle cx="8" cy="8" r="1.8" />
      <path d="M4 8h.1M12 8h.1" />
    </>
  ),
  gift: (
    <path d="M2 5.500h12V8H2ZM3.2 8v5.500h9.600V8M8 5.500v8M8 5.500C4 5.5 4 2 5.8 2S8 5.5 8 5.5 8.4 2 10.2 2 12 5.5 8 5.5" />
  ),
  music: (
    <>
      <circle cx="4.3" cy="12" r="1.8" />
      <circle cx="11.8" cy="10.5" r="1.8" />
      <path d="M6.1 12V3.500l7.5-1.500v8.5" />
    </>
  ),
  key: (
    <>
      <circle cx="5" cy="11" r="3" />
      <path d="m7.2 8.8 6.3-6.3M11 5l2 2M9.2 6.800l1.5 1.5" />
    </>
  ),
  leaf: <path d="M13.8 2.2C6 2 2.5 5.5 3.5 10.500c5 2 10.3-1.3 10.3-8.3ZM2 14.200c2-4 4.5-6 8-8" />,
};

/** The drawing alone, for the picker and the command search. */
export function SymbolIcon({ symbol, size = 16 }: { symbol: NoteSymbol; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {DRAWINGS[symbol]}
    </svg>
  );
}

/** A note's symbol before its title; nothing without one this version knows. */
export function SymbolMark({ symbol, size = 14 }: { symbol?: string | undefined; size?: number }) {
  const t = useT();
  const known = symbolOf(symbol);
  if (known === null) return null;
  const name = t(symbolName(known));
  return (
    <span className="note-symbol" role="img" aria-label={name} title={name}>
      <SymbolIcon symbol={known} size={size} />
    </span>
  );
}
