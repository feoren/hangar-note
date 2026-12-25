// The app's color sets (ADR 0045): the twelve of Hangar, each of the light or the dark mode, and
// the accent for buttons, focus, selection and links. `data-theme` stays light or dark for all that
// knows the two modes only (the note colors, the native title bar); a set's own surfaces are put on
// the root element and win over the blocks in styles.css. Every set keeps the contrasts of WCAG AA,
// high contrast those of AAA (appearance.test.ts).

import type { Theme } from "./colors";

/** In the order the settings show them: from light to dark, high contrast last. */
export const APPEARANCES = [
  "light",
  "paper",
  "sage",
  "blossom",
  "fog",
  "twilight",
  "ocean",
  "plum",
  "espresso",
  "dark",
  "midnight",
  "contrast",
] as const;
export type Appearance = (typeof APPEARANCES)[number];

export const ACCENTS = ["orange", "blue", "green", "violet", "pink"] as const;
export type Accent = (typeof ACCENTS)[number];
/** The orange of the logo. */
export const DEFAULT_ACCENT: Accent = "orange";

/** The set each mode shows. */
export type AppearancePair = Record<Theme, Appearance>;

export interface Surfaces {
  bg: string;
  panel: string;
  panelRaised: string;
  hover: string;
  border: string;
  text: string;
  muted: string;
}

/** The accent as text and rings is also the fill of a button; `on` is the text upon it. */
export interface AccentColors {
  accent: string;
  hover: string;
  on: string;
}

interface Definition {
  mode: Theme;
  surfaces: Surfaces;
  accents: Record<Accent, AccentColors>;
  /** Further tokens of styles.css that differ from the mode's block. */
  tokens: Readonly<Record<string, string>>;
}

function whiteOn(accent: string, hover: string): AccentColors {
  return { accent, hover, on: "#ffffff" };
}

function darkOn(accent: string, hover: string): AccentColors {
  return { accent, hover, on: "#0e1116" };
}

const LIGHT_ACCENTS: Record<Accent, AccentColors> = {
  orange: whiteOn("#875801", "#784e02"),
  blue: whiteOn("#0757ba", "#064aa0"),
  green: whiteOn("#14692d", "#105925"),
  violet: whiteOn("#6a3fc0", "#5c36a8"),
  pink: whiteOn("#a32b74", "#8d2564"),
};

/** A step deeper, for the light sets with tinted surfaces. */
const DEEP_ACCENTS: Record<Accent, AccentColors> = {
  orange: whiteOn("#784e02", "#694402"),
  blue: whiteOn("#0757b6", "#064a9c"),
  green: whiteOn("#146629", "#105622"),
  violet: whiteOn("#673dba", "#5934a2"),
  pink: whiteOn("#9e2a70", "#882460"),
};

const FOG_ACCENTS: Record<Accent, AccentColors> = {
  orange: whiteOn("#553700", "#472e00"),
  blue: whiteOn("#0b3d82", "#093471"),
  green: whiteOn("#0d4a1f", "#0a3f1a"),
  violet: whiteOn("#4a2a8a", "#3f2476"),
  pink: whiteOn("#721e52", "#621a47"),
};

const DARK_ACCENTS: Record<Accent, AccentColors> = {
  orange: darkOn("#ffb547", "#ffc674"),
  blue: darkOn("#5aa9ff", "#7fbcff"),
  green: darkOn("#4ac26b", "#6fd08a"),
  violet: darkOn("#b591ff", "#c6aaff"),
  pink: darkOn("#f584bf", "#f8a0ce"),
};

/** A step lighter, for the dark set with the lightest surfaces. */
const SOFT_ACCENTS: Record<Accent, AccentColors> = {
  orange: darkOn("#ffbf61", "#ffce86"),
  blue: darkOn("#7cbcff", "#9accff"),
  green: darkOn("#6dd38a", "#8bdda3"),
  violet: darkOn("#c6a9ff", "#d4bfff"),
  pink: darkOn("#f8a0cf", "#fab8db"),
};

const CONTRAST_ACCENTS: Record<Accent, AccentColors> = {
  orange: darkOn("#ffc266", "#ffd08a"),
  blue: darkOn("#8cc8ff", "#a3d3ff"),
  green: darkOn("#7ee2a0", "#98e8b3"),
  violet: darkOn("#cdb6ff", "#d7c5ff"),
  pink: darkOn("#ffa8d6", "#ffb9de"),
};

const DEFINITIONS: Record<Appearance, Definition> = {
  // Light and dark repeat the two blocks of styles.css (appearance.test.ts compares them).
  light: {
    mode: "light",
    surfaces: {
      bg: "#ffffff",
      panel: "#f3f5f8",
      panelRaised: "#ffffff",
      hover: "#e6eaef",
      border: "#d0d7de",
      text: "#1f2328",
      muted: "#59636e",
    },
    accents: LIGHT_ACCENTS,
    tokens: {},
  },
  // Warm off-white, a little sandy, with warm inks.
  paper: {
    mode: "light",
    surfaces: {
      bg: "#f2ece1",
      panel: "#e8e0d1",
      panelRaised: "#f7f3eb",
      hover: "#dcd2c0",
      border: "#d0c4ae",
      text: "#2c2721",
      muted: "#5b5143",
    },
    accents: DEEP_ACCENTS,
    tokens: {
      "--ok": "#1f6a2c",
      "--error": "#a8201f",
      "--danger": "#b3261e",
      "--brand-mark": "#9a6c1c",
      "--shadow": "rgb(60 44 20 / 18%)",
      "--scrim": "rgb(44 39 33 / 26%)",
      "--edge-shade": "12%",
    },
  },
  // Soft gray-green, like dried sage leaves: easy on the eyes over a long day.
  sage: {
    mode: "light",
    surfaces: {
      bg: "#e6ece4",
      panel: "#d9e1d7",
      panelRaised: "#f0f4ee",
      hover: "#cbd6c9",
      border: "#b9c6b7",
      text: "#1e2620",
      muted: "#47534a",
    },
    accents: DEEP_ACCENTS,
    tokens: {
      "--ok": "#1a6330",
      "--error": "#a41d22",
      "--danger": "#b3261e",
      "--shadow": "rgb(30 44 34 / 18%)",
      "--scrim": "rgb(30 44 34 / 26%)",
      "--edge-shade": "12%",
    },
  },
  // Pale dusty rose with warm plum inks.
  blossom: {
    mode: "light",
    surfaces: {
      bg: "#f3e8ea",
      panel: "#e9dadd",
      panelRaised: "#f9f2f3",
      hover: "#dfccd0",
      border: "#d0b8be",
      text: "#2b2024",
      muted: "#5b484f",
    },
    accents: DEEP_ACCENTS,
    tokens: {
      "--ok": "#1a6330",
      "--error": "#a41d22",
      "--danger": "#b3261e",
      "--shadow": "rgb(58 30 40 / 18%)",
      "--scrim": "rgb(58 30 40 / 26%)",
      "--edge-shade": "12%",
    },
  },
  // Medium gray, neither light nor dark: deep inks, so text still reads at 4.5 : 1 and more.
  fog: {
    mode: "light",
    surfaces: {
      bg: "#bfc3c9",
      panel: "#b3b8bf",
      panelRaised: "#c9ccd1",
      hover: "#a6acb4",
      border: "#959ba4",
      text: "#111418",
      muted: "#2e343b",
    },
    accents: FOG_ACCENTS,
    tokens: {
      "--ok": "#0f4d22",
      "--error": "#7f0f17",
      "--danger": "#8f1520",
      "--brand-mark": "#5e4310",
      "--shadow": "rgb(17 20 24 / 26%)",
      "--scrim": "rgb(17 20 24 / 24%)",
      "--drive": "#06543d",
      "--warn": "#7a3000",
      "--edge-shade": "34%",
    },
  },
  // Muted blue-gray: softer than dark, the surfaces closer together.
  twilight: {
    mode: "dark",
    surfaces: {
      bg: "#222a35",
      panel: "#29313d",
      panelRaised: "#313a47",
      hover: "#38424f",
      border: "#434e5c",
      text: "#dfe5ec",
      muted: "#a4afbc",
    },
    accents: SOFT_ACCENTS,
    tokens: {
      "--ok": "#6fc172",
      "--error": "#ff8a80",
      "--shadow": "rgb(5 8 12 / 40%)",
      "--scrim": "rgb(10 14 20 / 34%)",
      "--danger": "#ff8a80",
    },
  },
  // Deep sea: petrol surfaces and a cool, clear ink.
  ocean: {
    mode: "dark",
    surfaces: {
      bg: "#0a1a21",
      panel: "#10242d",
      panelRaised: "#172e38",
      hover: "#1f3843",
      border: "#2a4753",
      text: "#d5e6ea",
      muted: "#93adb5",
    },
    accents: DARK_ACCENTS,
    tokens: {
      "--ok": "#6fc172",
      "--error": "#ff8a80",
      "--shadow": "rgb(2 10 14 / 45%)",
      "--scrim": "rgb(2 10 14 / 38%)",
    },
  },
  // Deep violet, calm and a little warm.
  plum: {
    mode: "dark",
    surfaces: {
      bg: "#1a1320",
      panel: "#221a2a",
      panelRaised: "#2b2135",
      hover: "#362a42",
      border: "#453752",
      text: "#e6dcec",
      muted: "#ad9fb8",
    },
    accents: DARK_ACCENTS,
    tokens: {
      "--ok": "#6fc172",
      "--error": "#ff8a80",
      "--shadow": "rgb(9 5 13 / 45%)",
      "--scrim": "rgb(9 5 13 / 38%)",
    },
  },
  // Warm dark brown with a cream ink.
  espresso: {
    mode: "dark",
    surfaces: {
      bg: "#1b1512",
      panel: "#241c18",
      panelRaised: "#2d2420",
      hover: "#392e28",
      border: "#4a3c34",
      text: "#ebe1d7",
      muted: "#b5a496",
    },
    accents: DARK_ACCENTS,
    tokens: {
      "--ok": "#6fc172",
      "--error": "#ff8a80",
      "--shadow": "rgb(12 8 5 / 45%)",
      "--scrim": "rgb(12 8 5 / 38%)",
    },
  },
  dark: {
    mode: "dark",
    surfaces: {
      bg: "#0e1116",
      panel: "#151a21",
      panelRaised: "#1c222b",
      hover: "#222a35",
      border: "#262e39",
      text: "#d6dde6",
      muted: "#8592a3",
    },
    accents: DARK_ACCENTS,
    tokens: {},
  },
  // Almost black and very calm: the window is off on OLED screens, the text a little dimmer.
  midnight: {
    mode: "dark",
    surfaces: {
      bg: "#030405",
      panel: "#08090b",
      panelRaised: "#0e1013",
      hover: "#15181c",
      border: "#1b1f24",
      text: "#c4ccd5",
      muted: "#8792a0",
    },
    accents: DARK_ACCENTS,
    tokens: {
      "--shadow": "rgb(0 0 0 / 60%)",
      "--scrim": "rgb(0 0 0 / 45%)",
    },
  },
  // Dark on purpose: agent CLIs draw for dark terminals, and most operating systems' contrast
  // themes are dark. Black, white text, light edges and strong colors.
  contrast: {
    mode: "dark",
    surfaces: {
      bg: "#000000",
      panel: "#000000",
      panelRaised: "#0a0a0a",
      hover: "#262626",
      border: "#9a9a9a",
      text: "#ffffff",
      muted: "#d4d4d4",
    },
    accents: CONTRAST_ACCENTS,
    tokens: {
      "--ok": "#5ee27a",
      "--error": "#ff8a8a",
      "--danger": "#ff8a8a",
      "--brand-mark": "#ffe7b8",
      "--shadow": "rgb(255 255 255 / 0%)",
      "--scrim": "rgb(0 0 0 / 55%)",
      "--field-edge": "60%",
    },
  },
};

export function appearanceMode(appearance: Appearance): Theme {
  return DEFINITIONS[appearance].mode;
}

/** The sets of one mode, in the order of the settings. */
export function appearancesOfMode(mode: Theme): Appearance[] {
  return APPEARANCES.filter((appearance) => appearanceMode(appearance) === mode);
}

export function surfaces(appearance: Appearance): Surfaces {
  return DEFINITIONS[appearance].surfaces;
}

export function accentColors(appearance: Appearance, accent: Accent): AccentColors {
  return DEFINITIONS[appearance].accents[accent];
}

/** What the settings store of the color sets; an older backend leaves them out. */
export interface AppearancePrefs {
  lightAppearance?: Appearance;
  darkAppearance?: Appearance;
  accent?: Accent;
}

/** The set of each mode; one that is unknown or of the other mode is the plain light or dark. */
export function appearancePair(prefs: AppearancePrefs): AppearancePair {
  const side = (mode: Theme, value: Appearance | undefined) =>
    appearancesOfMode(mode).find((appearance) => appearance === value) ?? mode;
  return {
    light: side("light", prefs.lightAppearance),
    dark: side("dark", prefs.darkAppearance),
  };
}

export function accentOf(prefs: AppearancePrefs): Accent {
  return ACCENTS.find((accent) => accent === prefs.accent) ?? DEFAULT_ACCENT;
}

/** `share` of `over` on `under`, both `#rrggbb`. */
function mix(over: string, under: string, share: number): string {
  const part = (at: number) => {
    const [a, b] = [over, under].map((hex) => parseInt(hex.slice(at, at + 2), 16));
    return Math.round((a ?? 0) * share + (b ?? 0) * (1 - share))
      .toString(16)
      .padStart(2, "0");
  };
  return `#${part(1)}${part(3)}${part(5)}`;
}

/** The CSS custom properties of a set with an accent, as put on the root element. */
export function appearanceTokens(appearance: Appearance, accent: Accent): Record<string, string> {
  const { mode, surfaces: s, tokens } = DEFINITIONS[appearance];
  const a = accentColors(appearance, accent);
  return {
    "--bg": s.bg,
    "--panel": s.panel,
    "--panel-raised": s.panelRaised,
    "--hover": s.hover,
    "--border": s.border,
    "--text": s.text,
    "--muted": s.muted,
    "--accent": a.accent,
    "--primary": a.accent,
    "--primary-hover": a.hover,
    "--on-primary": a.on,
    // A chosen row, and the table of the paper look (styles.css).
    "--selected": mix(a.accent, s.bg, mode === "light" ? 0.1 : 0.12),
    "--table": mode === "light" ? s.panel : s.bg,
    ...tokens,
  };
}

/** Every token any set changes, so a switch clears what the one before it left. */
const ALL_TOKENS: readonly string[] = [
  ...new Set(APPEARANCES.flatMap((each) => Object.keys(appearanceTokens(each, DEFAULT_ACCENT)))),
];

/** Shows a set with an accent in this window. */
export function applyAppearance(appearance: Appearance, accent: Accent): void {
  const root = document.documentElement;
  root.dataset.theme = appearanceMode(appearance);
  root.dataset.appearance = appearance;
  const tokens = appearanceTokens(appearance, accent);
  for (const name of ALL_TOKENS) {
    const value = tokens[name];
    if (value === undefined) root.style.removeProperty(name);
    else root.style.setProperty(name, value);
  }
}
