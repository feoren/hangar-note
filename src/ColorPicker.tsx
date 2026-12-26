// The picker of an own color (ADR 0041), a small modal <dialog> inside the window: the system's
// color dialog would take the focus from a sticky note. Hue, strength, the hex value and a preview
// of a note in both themes. Enter saves, Escape closes, and the focus goes back where it was.

import { useEffect, useId, useRef, useState } from "react";

import {
  customTone,
  hexToHsl,
  strengthOf,
  hslToHex,
  isCustomColor,
  toneVariables,
  type CustomColor,
  type Theme,
} from "./colors";
import { useT, type MessageKey } from "./i18n";
import { endsComposition } from "./shortcuts";

const THEMES: readonly { theme: Theme; label: MessageKey }[] = [
  { theme: "light", label: "colorPicker.light" },
  { theme: "dark", label: "colorPicker.dark" },
];

/** A typed value as a color: with or without `#`, in either case; `null` while it is none. */
export function typedColor(text: string): CustomColor | null {
  const value = `#${text.trim().replace(/^#/, "").toLowerCase()}`;
  return isCustomColor(value) ? value : null;
}

interface Props {
  /** The color being changed; without one a new color is picked. */
  initial?: CustomColor | undefined;
  /** The palette's other colors, which a changed color must not repeat. */
  taken?: readonly CustomColor[] | undefined;
  /** Stores the color; the dialog stays open with a message when it rejects. */
  onSave: (color: CustomColor) => Promise<unknown>;
  onClose: () => void;
  /**
   * What gets the focus when the picker is gone, the menu that opened it having closed before;
   * `null` when the caller has moved the focus itself.
   */
  returnFocus: () => HTMLElement | null;
}

export function ColorPicker({ initial, taken = [], onSave, onClose, returnFocus }: Props) {
  const t = useT();
  const id = useId();
  const dialog = useRef<HTMLDialogElement>(null);
  const hueInput = useRef<HTMLInputElement>(null);
  const [start] = useState(() => initial ?? hslToHex(200, 0.7, 0.55));
  const [hue, setHue] = useState(() => Math.round(hexToHsl(start).h));
  const [strength, setStrength] = useState(() => Math.round(strengthOf(start) * 100));
  const [text, setText] = useState<string>(start);
  const [failed, setFailed] = useState(false);
  const color = typedColor(text);
  const exists =
    color !== null && color !== initial && initial !== undefined && taken.includes(color);

  // The newest one: the caller's closure sees what changed while the picker was open.
  const back = useRef(returnFocus);
  useEffect(() => {
    back.current = returnFocus;
  });

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    hueInput.current?.focus();
    return () => {
      back.current()?.focus();
    };
  }, []);

  const slide = (nextHue: number, nextStrength: number) => {
    setHue(nextHue);
    setStrength(nextStrength);
    setText(hslToHex(nextHue, nextStrength / 100, 0.55));
    setFailed(false);
  };

  const type = (value: string) => {
    setText(value);
    setFailed(false);
    const typed = typedColor(value);
    if (typed === null) return;
    const { h } = hexToHsl(typed);
    setHue(Math.round(h));
    setStrength(Math.round(strengthOf(typed) * 100));
  };

  const save = () => {
    if (color === null || exists) return;
    onSave(color).then(onClose, () => {
      setFailed(true);
    });
  };

  return (
    <dialog
      ref={dialog}
      className="color-picker"
      aria-labelledby={`${id}-title`}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      // The window's own shortcuts and the menu or sheet below never see its keys.
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.key === "Escape") {
          event.preventDefault();
          if (!endsComposition(event.nativeEvent)) onClose();
        }
      }}
    >
      <form
        className="color-picker-box"
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <h2 id={`${id}-title`}>
          {t(initial === undefined ? "colorPicker.new" : "colorPicker.change")}
        </h2>
        <div className="color-preview" role="group" aria-label={t("colorPicker.preview")}>
          {THEMES.map(({ theme, label }) => (
            <div
              key={theme}
              className="color-sample"
              style={toneVariables(customTone(color ?? start, theme))}
            >
              <span className="color-sample-head">{t(label)}</span>
              <span className="color-sample-body">{t("colorPicker.sample")}</span>
            </div>
          ))}
        </div>
        <label className="color-slider">
          <span>{t("colorPicker.hue")}</span>
          <input
            ref={hueInput}
            className="hue"
            type="range"
            min={0}
            max={359}
            value={hue}
            onChange={(event) => {
              slide(Number(event.target.value), strength);
            }}
          />
        </label>
        <label className="color-slider">
          <span>{t("colorPicker.strength")}</span>
          <input
            type="range"
            min={0}
            max={100}
            value={strength}
            onChange={(event) => {
              slide(hue, Number(event.target.value));
            }}
          />
        </label>
        <label className="color-hex">
          <span>{t("colorPicker.hex")}</span>
          <input
            type="text"
            value={text}
            maxLength={7}
            autoComplete="off"
            spellCheck={false}
            aria-invalid={color === null || exists}
            aria-describedby={`${id}-hint`}
            onChange={(event) => {
              type(event.target.value);
            }}
          />
        </label>
        <p className="color-picker-hint" id={`${id}-hint`} role="status">
          {color === null
            ? t("colorPicker.hexBad")
            : exists
              ? t("colorPicker.exists")
              : failed
                ? t("settings.failed")
                : ""}
        </p>
        <div className="color-picker-actions">
          <button type="button" className="secondary-button" onClick={onClose}>
            {t("colorPicker.cancel")}
          </button>
          <button type="submit" className="primary-button" disabled={color === null || exists}>
            {t(initial === undefined ? "colorPicker.add" : "colorPicker.save")}
          </button>
        </div>
      </form>
    </dialog>
  );
}
