// The color sets in the settings (ADR 0045), as in Hangar: one tile per set, a small window drawn in
// its own colors, "Same as system" first; while that is chosen, the set for each mode; then the
// accent. A chosen set becomes the one of its mode, so the sun and moon in the sidebar switch
// between the person's own two.

import type { ReactNode } from "react";

import type { NoteTint, Settings } from "./api";
import {
  accentColors,
  accentOf,
  ACCENTS,
  appearanceMode,
  appearancePair,
  APPEARANCES,
  appearancesOfMode,
  surfaces,
  type Accent,
  type Appearance,
} from "./appearance";
import { noteTone, type Theme } from "./colors";
import { DENSITIES, DENSITY_NAMES, densityOf } from "./density";
import { useT, type MessageKey } from "./i18n";
import { CheckIcon } from "./icons";

const APPEARANCE_NAMES: Record<Appearance, MessageKey> = {
  light: "settings.themeLight",
  paper: "settings.themePaper",
  sage: "settings.themeSage",
  blossom: "settings.themeBlossom",
  fog: "settings.themeFog",
  twilight: "settings.themeTwilight",
  ocean: "settings.themeOcean",
  plum: "settings.themePlum",
  espresso: "settings.themeEspresso",
  dark: "settings.themeDark",
  midnight: "settings.themeMidnight",
  contrast: "settings.themeContrast",
};

const ACCENT_NAMES: Record<Accent, MessageKey> = {
  orange: "settings.accentOrange",
  blue: "settings.accentBlue",
  green: "settings.accentGreen",
  violet: "settings.accentViolet",
  pink: "settings.accentPink",
};

function ofMode(mode: Theme, appearance: Appearance): Partial<Settings> {
  return mode === "light" ? { lightAppearance: appearance } : { darkAppearance: appearance };
}

export function AppearanceFields({
  settings,
  theme,
  onChange,
}: {
  settings: Settings;
  /** The mode on screen, for the accent dots. */
  theme: Theme;
  onChange: (change: Partial<Settings>) => void;
}) {
  const t = useT();
  const pair = appearancePair(settings);
  const accent = accentOf(settings);
  const tint = settings.noteTint ?? "calm";
  const fixed = settings.theme === "system" ? null : pair[settings.theme];
  return (
    <>
      <fieldset className="field">
        <legend>{t("settings.theme")}</legend>
        <div className="appearance-grid">
          <Tile
            value="system"
            name={t("settings.themeSystem")}
            checked={fixed === null}
            onSelect={() => {
              onChange({ theme: "system" });
            }}
          >
            <Preview appearance={pair.light} accent={accent} tint={tint} />
            <Preview appearance={pair.dark} accent={accent} tint={tint} />
          </Tile>
          {APPEARANCES.map((appearance) => (
            <Tile
              key={appearance}
              value={appearance}
              name={t(APPEARANCE_NAMES[appearance])}
              checked={fixed === appearance}
              onSelect={() => {
                const mode = appearanceMode(appearance);
                onChange({ theme: mode, ...ofMode(mode, appearance) });
              }}
            >
              <Preview appearance={appearance} accent={accent} tint={tint} />
            </Tile>
          ))}
        </div>
      </fieldset>
      {fixed === null &&
        (["light", "dark"] as const).map((mode) => (
          <label key={mode} className="field">
            <span>{t(mode === "light" ? "settings.systemLight" : "settings.systemDark")}</span>
            <select
              value={pair[mode]}
              onChange={(event) => {
                const next = appearancesOfMode(mode).find((each) => each === event.target.value);
                if (next !== undefined) onChange(ofMode(mode, next));
              }}
            >
              {appearancesOfMode(mode).map((each) => (
                <option key={each} value={each}>
                  {t(APPEARANCE_NAMES[each])}
                </option>
              ))}
            </select>
          </label>
        ))}
      <fieldset className="field">
        <legend>{t("settings.density")}</legend>
        <div className="segmented">
          {DENSITIES.map((density) => (
            <label
              key={density}
              className={densityOf(settings.density) === density ? "selected" : ""}
            >
              <input
                type="radio"
                name="density"
                value={density}
                checked={densityOf(settings.density) === density}
                onChange={() => {
                  onChange({ density });
                }}
              />
              {t(DENSITY_NAMES[density])}
            </label>
          ))}
        </div>
        <p className="field-hint">{t("settings.densityHint")}</p>
      </fieldset>
      <fieldset className="field">
        <legend>{t("settings.accent")}</legend>
        <div className="accent-choices">
          {ACCENTS.map((each) => (
            <label key={each} title={t(ACCENT_NAMES[each])}>
              <input
                type="radio"
                name="accent"
                value={each}
                aria-label={t(ACCENT_NAMES[each])}
                checked={accent === each}
                onChange={() => {
                  onChange({ accent: each });
                }}
              />
              <span style={{ background: accentColors(pair[theme], each).accent }} />
            </label>
          ))}
        </div>
        <span className="field-hint">{t("settings.accentHelp")}</span>
      </fieldset>
    </>
  );
}

function Tile({
  value,
  name,
  checked,
  onSelect,
  children,
}: {
  value: Appearance | "system";
  name: string;
  checked: boolean;
  onSelect: () => void;
  children: ReactNode;
}) {
  // "Same as system" stands for two sets and keeps the page's own colors.
  const own = value === "system" ? null : surfaces(value);
  return (
    <label
      className="appearance-option"
      style={own === null ? undefined : { background: own.panelRaised, color: own.text }}
    >
      <input type="radio" name="appearance" value={value} checked={checked} onChange={onSelect} />
      <span className="appearance-preview" aria-hidden="true">
        {children}
      </span>
      <span
        className="appearance-name"
        style={own === null ? undefined : { borderTopColor: own.border }}
      >
        <span>{name}</span>
        {checked && <CheckIcon size={14} />}
      </span>
    </label>
  );
}

/** The window in small: the sidebar, two rows of the list and an open note. Decoration only. */
function Preview({
  appearance,
  accent,
  tint,
}: {
  appearance: Appearance;
  accent: Accent;
  tint: NoteTint;
}) {
  const s = surfaces(appearance);
  const note = noteTone("lemon", appearanceMode(appearance));
  const line = (background: string, width: string) => <span style={{ background, width }} />;
  return (
    <span className="appearance-window" style={{ background: s.bg, borderColor: s.border }}>
      <span className="appearance-side" style={{ background: s.panel, borderColor: s.border }}>
        <span style={{ background: accentColors(appearance, accent).accent, width: "80%" }} />
        {line(s.muted, "60%")}
        {line(s.muted, "70%")}
      </span>
      <span className="appearance-lines">
        {line(s.text, "85%")}
        {line(s.muted, "60%")}
        {line(s.text, "75%")}
        {line(s.muted, "45%")}
      </span>
      <span
        className="appearance-note"
        style={{
          background: tint === "full" ? note.background : s.bg,
          borderTopColor: note.edge,
        }}
      >
        {line(tint === "full" ? note.text : s.text, "80%")}
        {line(tint === "full" ? note.muted : s.muted, "55%")}
      </span>
    </span>
  );
}
