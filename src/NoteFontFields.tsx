// The notes' font and text size on the settings page (ADR 0042): each font drawn in itself with a
// sample, and the size with its steps, so both are found without knowing the keys.

import { useId } from "react";

import type { NoteFont } from "./api";
import { useT, type Language } from "./i18n";
import { NOTE_FONT_GROUPS, SHIPPED_FONTS } from "./noteFonts";
import { currentPlatform, textSizeShortcutLabel } from "./shortcuts";
import { formatTextSize, stepSize, TEXT_SIZE_DEFAULT } from "./textSize";

export function NoteFontField({
  font,
  onFont,
}: {
  font: NoteFont;
  onFont: (font: NoteFont) => void;
}) {
  const t = useT();
  const id = useId();
  return (
    <fieldset className="field">
      <legend>{t("settings.noteFont")}</legend>
      <p className="field-hint">{t("settings.noteFontHint")}</p>
      {NOTE_FONT_GROUPS.map(({ group, fonts }) => (
        <div key={group} className="font-group" role="group" aria-labelledby={`${id}-${group}`}>
          <p className="font-group-name" id={`${id}-${group}`}>
            {t(`fonts.${group}`)}
          </p>
          <div className="font-choices">
            {fonts.map((value) => (
              <label key={value} className="font-choice">
                <input
                  type="radio"
                  name={id}
                  value={value}
                  checked={font === value}
                  onChange={() => {
                    onFont(value);
                  }}
                />
                <span
                  className="font-choice-text"
                  style={
                    value === "system"
                      ? undefined
                      : { fontFamily: `"${SHIPPED_FONTS[value].family}", var(--note-fallback)` }
                  }
                >
                  <span className="font-choice-name">
                    {value === "system" ? t("fonts.system") : SHIPPED_FONTS[value].name}
                  </span>
                  <span className="font-choice-sample">{t("fonts.sample")}</span>
                </span>
              </label>
            ))}
          </div>
        </div>
      ))}
    </fieldset>
  );
}

export function TextSizeField({
  size,
  language,
  onSize,
}: {
  size: number;
  language: Language;
  onSize: (size: number) => void;
}) {
  const t = useT();
  const smaller = stepSize(size, -1);
  const larger = stepSize(size, 1);
  // `aria-disabled` rather than `disabled`: a disabled button drops the keyboard focus onto the
  // page, at the last step or after a reset.
  const step = (next: number) => () => {
    if (next !== size) onSize(next);
  };
  return (
    <fieldset className="field">
      <legend>{t("settings.textSize")}</legend>
      <p className="field-hint">
        {t("settings.textSizeHint", { keys: textSizeShortcutLabel(currentPlatform(), t) })}
      </p>
      <div className="text-size">
        <button
          type="button"
          className="secondary-button"
          aria-label={t("textSize.smaller")}
          title={t("textSize.smaller")}
          aria-disabled={smaller === size}
          onClick={step(smaller)}
        >
          −
        </button>
        <output aria-live="polite">{formatTextSize(size, language)}</output>
        <button
          type="button"
          className="secondary-button"
          aria-label={t("textSize.larger")}
          title={t("textSize.larger")}
          aria-disabled={larger === size}
          onClick={step(larger)}
        >
          +
        </button>
        <button
          type="button"
          className="secondary-button"
          aria-disabled={size === TEXT_SIZE_DEFAULT}
          onClick={step(TEXT_SIZE_DEFAULT)}
        >
          {t("textSize.reset")}
        </button>
      </div>
    </fieldset>
  );
}
