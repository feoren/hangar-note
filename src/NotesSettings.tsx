// The settings of the notes area: a menu of sections beside their content (SettingsTabs.tsx), as in
// Hangar, on the page itself. A change is saved at once and takes effect at once in every window.
//
// - General: language, "Start with the system", the app's own updates (UpdateSection.tsx, ADR 0014;
//   Help's "Check for updates" leads there).
// - Appearance: color set and accent (AppearanceFields.tsx, ADR 0045), lines per note in
//   the list, note color (ADR 0057), look (ADR 0004), font and text size (ADR 0042), line numbers.
// - Notes: where sticky notes open (ADR 0043), templates (TemplatesSection.tsx, ADR 0015), earlier
//   versions (VersionsSection.tsx, ADR 0019).
// - Colors: the color of new notes, own colors (ADR 0041), names of the fixed ones (ADR 0002).
// - Shortcuts: the combinations for the whole system (ADR 0012, ADR 0017).
// - Dictation: on or off, key, language, speech model (DictationSettings.tsx, ADR 0049).
// - Sync and apps: where syncing through Hangar Drive stands (shown only, since it is confirmed and
//   turned off in Hangar Drive) and the Hangar family (FamilySection.tsx, ADR 0013).

import { useEffect, useId, useRef, useState } from "react";

import {
  setNoteTextSize,
  addOwnColor,
  removeOwnColor,
  setAutostart,
  setClipboardNoteShortcut,
  setScreenClipShortcut,
  setInboxShortcut,
  setNewNoteShortcut,
  setQuickSearchShortcut,
  setSettings,
  updateOwnColor,
  type Settings,
  type ShortcutState,
  type ListLines,
  type NoteTint,
  type StickyOpen,
} from "./api";
import { AppearanceFields } from "./AppearanceFields";
import { resetChatConsents } from "./chatApi";
import { NoteFontField, TextSizeField } from "./NoteFontFields";
import { shippedFont } from "./noteFonts";
import { TEXT_SIZE_DEFAULT } from "./textSize";
import { settingsWith, type AppSettings } from "./appSettings";
import { ColorPicker } from "./ColorPicker";
import { DictationSettings } from "./DictationSettings";
import { errorMessage } from "./errors";
import { FamilySection } from "./FamilySection";
import {
  allColorNames,
  colorLabelKey,
  colorName,
  MAX_COLOR_NAME_LENGTH,
  MAX_OWN_COLORS,
  NOTE_COLORS,
  paletteColors,
  swatchColor,
  withColorName,
  type CustomColor,
  type FixedColor,
} from "./colors";
import { driveSyncText, driveSyncTone, useDriveSync, type DriveSyncTone } from "./driveSync";
import { relativeTime } from "./format";
import {
  LANGUAGE_NAMES,
  LANGUAGES,
  useT,
  type Language,
  type MessageKey,
  type Translate,
} from "./i18n";
import {
  AlertIcon,
  BackIcon,
  CheckIcon,
  CloseIcon,
  CloudCheckIcon,
  InfoIcon,
  PlusIcon,
} from "./icons";
import { AREA_LINE_NUMBERS, useLineNumbers } from "./lineNumbersChoice";
import { lockedSetMinutes } from "./lockedApi";
import { LinkHintsSection } from "./LinkHintsSection";
import { LockedSection } from "./LockedSection";
import { LOOK_HINTS, LOOK_NAMES, LOOKS, type Look } from "./looks";
import {
  CLIPBOARD_NOTE_SHORTCUTS,
  clipboardNoteShortcutLabel,
  screenClipShortcutLabel,
  SCREEN_CLIP_SHORTCUTS,
  inboxShortcutLabel,
  currentPlatform,
  NEW_NOTE_SHORTCUTS,
  newNoteShortcutLabel,
  QUICK_SEARCH_SHORTCUTS,
  INBOX_SHORTCUTS,
  quickSearchShortcutLabel,
  type Platform,
  endsComposition,
} from "./shortcuts";
import { SettingsTabs } from "./SettingsTabs";
import { ReminderSettings } from "./ReminderSettings";
import {
  askedSection,
  forgetAskedSection,
  SECTION_NAMES,
  settingsSections,
  type SettingsSection,
} from "./settingsSections";
import { SnippetsSection } from "./SnippetsSection";
import { TemplatesSection } from "./TemplatesSection";
import { UpdateSection } from "./UpdateSection";
import { VersionsSection } from "./VersionsSection";

const PLATFORM = currentPlatform();

const STICKY_OPEN: readonly { value: StickyOpen; label: MessageKey }[] = [
  { value: "window", label: "settings.openStickiesWindow" },
  { value: "tabs", label: "settings.openStickiesTabs" },
];

const NOTE_TINTS: readonly { value: NoteTint; label: MessageKey }[] = [
  { value: "calm", label: "settings.noteTintCalm" },
  { value: "full", label: "settings.noteTintFull" },
];

const LIST_LINES: readonly ListLines[] = [1, 2, 3];

/**
 * One key combination for the whole system: a choice of fixed combinations and "Off", its hint
 * below, or in its place the calm sentence that another program holds it (ADR 0012, ADR 0017).
 */
function GlobalShortcutField<C extends string>({
  title,
  hint,
  choices,
  value,
  state,
  labelOf,
  onChoose,
}: {
  title: string;
  hint: string;
  choices: readonly C[];
  value: C;
  state: ShortcutState | undefined;
  labelOf: (choice: C, platform: Platform, t: Translate) => string | null;
  onChoose: (choice: C) => void;
}) {
  const t = useT();
  const hintId = useId();
  const labelId = useId();
  return (
    <label className="field">
      <span id={labelId}>{title}</span>
      {/* Named by the title alone: the hint inside the label is its description. */}
      <select
        value={value}
        disabled={state === "unavailable"}
        aria-labelledby={labelId}
        aria-describedby={hintId}
        onChange={(event) => {
          const choice = choices.find((each) => each === event.target.value);
          if (choice !== undefined) onChoose(choice);
        }}
      >
        {choices.map((choice) => (
          <option key={choice} value={choice}>
            {labelOf(choice, PLATFORM, t) ?? t("settings.newNoteShortcutOff")}
          </option>
        ))}
      </select>
      {/* Taken by another program, or not delivered everywhere by this desktop: said calmly in
          place of the hint, never as an error. */}
      <span className="field-hint" id={hintId} role="status">
        {state === "taken"
          ? t("settings.newNoteShortcutTaken")
          : state === "unreliable"
            ? t("settings.shortcutUnreliable")
            : state === "unavailable"
              ? t("settings.clipboardNoteUnavailable")
              : hint}
      </span>
    </label>
  );
}

/** Whether notes open in the notes area show line numbers; kept like the switch under the note. */
function LineNumbersField() {
  const t = useT();
  const hintId = useId();
  const [on, setOn] = useLineNumbers(AREA_LINE_NUMBERS);
  return (
    <div className="field">
      <label className="check-field">
        <input
          type="checkbox"
          name="lineNumbers"
          checked={on}
          aria-describedby={hintId}
          onChange={(event) => {
            setOn(event.target.checked);
          }}
        />
        {t("settings.lineNumbers")}
      </label>
      <span className="field-hint" id={hintId}>
        {t("settings.lineNumbersHint")}
      </span>
    </div>
  );
}

/** The sentence for a failed change: the code's own one (errors.ts), else the general one. */
export function settingsError(error: unknown): MessageKey {
  const message = errorMessage(error, "action");
  return message === null || message.key === "error.failed" ? "settings.failed" : message.key;
}

export function NotesSettings({
  app,
  onBack,
  revealUpdates,
  onUpdatesRevealed,
}: {
  app: AppSettings;
  onBack: () => void;
  /** Help's "Check for updates" asks for the section on updates (UpdateSection.tsx). */
  revealUpdates: boolean;
  onUpdatesRevealed: () => void;
}) {
  const t = useT();
  /** The sentence of the last failed change, `null` while everything worked. */
  const [failed, setFailed] = useState<MessageKey | null>(null);
  const id = useId();
  const hintId = useId();
  const [chosen, setChosen] = useState<SettingsSection>(askedSection);
  useEffect(forgetAskedSection, []);
  /** The picker: a new color (`null`), or the own color being changed. */
  const [picking, setPicking] = useState<{ color: CustomColor | null } | null>(null);
  /** Where the focus goes when the picker closes: an own color's swatch, `null` the plus. */
  const backTo = useRef<CustomColor | null>(null);
  const { settings, applySaved, applyAutostart, applyShortcut, applyUpdateChecks } = app;
  const { applyKeepVersions } = app;
  // The updates are in the first section; it stays open once they are shown.
  if (revealUpdates && chosen !== "general") setChosen("general");
  if (!settings) return null;

  const sections = settingsSections(
    settings.newNoteShortcut !== undefined ||
      settings.quickSearchShortcut !== undefined ||
      settings.clipboardNoteShortcut !== undefined,
  );
  const section = sections.includes(chosen) ? chosen : "general";
  const choose = (next: SettingsSection) => {
    setChosen(next);
    // What failed belongs to the section it was changed in.
    setFailed(null);
  };

  const save = (change: Partial<Settings>) => {
    setSettings(settingsWith(settings, app.look, change))
      .then((saved) => {
        applySaved(saved);
        setFailed(null);
      })
      .catch((e: unknown) => {
        setFailed(settingsError(e));
      });
  };

  const own = settings.ownColors ?? [];
  const names = allColorNames(settings.colorNames, own);

  /** The swatch of an own color in its row; without one, the tile for a new color. */
  const paletteTarget = (color: CustomColor | null) =>
    document.querySelector<HTMLElement>(
      color === null ? ".swatch.add" : `[data-own-color="${color}"]`,
    );

  const openPicker = (color: CustomColor | null) => {
    backTo.current = color;
    setPicking({ color });
  };

  /** The row goes with its color: the focus moves to the next one. */
  const removeOwn = (color: CustomColor) => {
    const next = own[own.findIndex((each) => each.color === color) + 1]?.color ?? null;
    void changePalette(removeOwnColor(color)).then(
      () => {
        requestAnimationFrame(() => {
          const active = document.activeElement;
          if (active === null || active === document.body) paletteTarget(next)?.focus();
        });
      },
      () => null,
    );
  };

  /** A change of the palette: taken over, and a failure said like any other change's. */
  const changePalette = (change: Promise<Settings | null>) =>
    change.then(
      (saved) => {
        if (saved) applySaved(saved);
        setFailed(null);
        return saved;
      },
      (e: unknown) => {
        setFailed(settingsError(e));
        throw e;
      },
    );

  const savePicked = async (picked: CustomColor) => {
    const edited = picking?.color ?? null;
    if (edited === null) {
      const saved = await changePalette(addOwnColor(picked));
      // With the palette full the tile is gone: then the new color's row.
      if (own.length + 1 >= MAX_OWN_COLORS) backTo.current = picked;
      // The new color is chosen at once.
      if (!saved) return;
      setSettings(settingsWith(saved, app.look, { newNoteColor: picked }))
        .then(applySaved)
        .catch((e: unknown) => {
          setFailed(settingsError(e));
        });
    } else {
      const name = own.find((each) => each.color === edited)?.name ?? "";
      await changePalette(updateOwnColor(edited, picked, name));
      // The row has a new key now, so its swatch is a new element.
      backTo.current = picked;
    }
  };

  const saveOwnName = (color: CustomColor, name: string, value: string) => {
    if (value.trim() === name) return;
    void changePalette(updateOwnColor(color, color, value.trim())).catch(() => null);
  };

  const saveName = (color: FixedColor, value: string) => {
    const names = withColorName(settings.colorNames, color, value);
    if (names[color] === settings.colorNames[color]) return;
    save({ colorNames: names });
  };

  return (
    <>
      <header className="pane-head full-width">
        <button
          type="button"
          className="icon-button"
          aria-label={t("notes.back")}
          title={t("notes.back")}
          onClick={onBack}
        >
          <BackIcon />
        </button>
        <h1>{t("notes.settings")}</h1>
      </header>
      <div className="settings-page">
        <div className="settings-body">
          <SettingsTabs id={id} sections={sections} section={section} onSection={choose} />
          <div
            // A new element per section, so each starts at its top.
            key={section}
            className="settings-panel"
            role="tabpanel"
            id={`${id}-panel`}
            aria-labelledby={`${id}-tab-${section}`}
            tabIndex={0}
          >
            <h2>{t(SECTION_NAMES[section])}</h2>
            {failed !== null && (
              <p className="settings-failed error-text" role="alert">
                {t(failed)}
              </p>
            )}
            {section === "general" && (
              <>
                <label className="field">
                  <span>{t("settings.language")}</span>
                  <select
                    value={settings.language ?? ""}
                    onChange={(event) => {
                      const value = LANGUAGES.find((code) => code === event.target.value) ?? null;
                      save({ language: value });
                    }}
                  >
                    <option value="">{t("settings.languageSystem")}</option>
                    {LANGUAGES.map((code) => (
                      <option key={code} value={code}>
                        {LANGUAGE_NAMES[code]}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="check-field">
                  <input
                    type="checkbox"
                    checked={settings.autostart}
                    onChange={(event) => {
                      const enabled = event.target.checked;
                      setAutostart(enabled)
                        .then((now) => {
                          applyAutostart(now);
                          setFailed(null);
                        })
                        .catch((e: unknown) => {
                          setFailed(settingsError(e));
                        });
                    }}
                  />
                  {t("settings.autostart")}
                </label>
                {settings.autostartAllUsers && (
                  <p className="field-hint">{t("settings.autostartAllUsers")}</p>
                )}

                {settings.remindersSupported !== undefined && (
                  <ReminderSettings
                    enabled={settings.reminders ?? true}
                    time={settings.reminderTime ?? "09:00"}
                    supported={settings.remindersSupported}
                    onChange={save}
                  />
                )}

                <UpdateSection
                  settings={settings}
                  language={app.language}
                  onUpdateChecks={(enabled) => {
                    applyUpdateChecks(enabled);
                    setFailed(null);
                  }}
                  onFailed={(e: unknown) => {
                    setFailed(settingsError(e));
                  }}
                  reveal={revealUpdates}
                  onRevealed={onUpdatesRevealed}
                />
              </>
            )}
            {section === "appearance" && (
              <>
                <AppearanceFields settings={settings} theme={app.theme} onChange={save} />

                {/* The paper look has cards, not a list. */}
                {app.look === "hangar" && (
                  <fieldset className="field">
                    <legend>{t("settings.listLines")}</legend>
                    <div className="segmented">
                      {LIST_LINES.map((lines) => (
                        <label
                          key={lines}
                          className={(settings.listLines ?? 2) === lines ? "selected" : ""}
                        >
                          <input
                            type="radio"
                            name="listLines"
                            value={lines}
                            checked={(settings.listLines ?? 2) === lines}
                            onChange={() => {
                              save({ listLines: lines });
                            }}
                          />
                          {lines}
                        </label>
                      ))}
                    </div>
                    <p className="field-hint">{t("settings.listLinesHint")}</p>
                  </fieldset>
                )}

                <div className="field">
                  <label className="check-field">
                    <input
                      type="checkbox"
                      name="listPictures"
                      checked={settings.listPictures ?? true}
                      onChange={(event) => {
                        save({ listPictures: event.target.checked });
                      }}
                    />
                    {t("settings.listPictures")}
                  </label>
                  <p className="field-hint">{t("settings.listPicturesHint")}</p>
                </div>

                {/* The paper look and the sticky notes are always in full color (ADR 0057). */}
                {app.look === "hangar" && (
                  <fieldset className="field">
                    <legend>{t("settings.noteTint")}</legend>
                    <div className="segmented">
                      {NOTE_TINTS.map(({ value, label }) => (
                        <label
                          key={value}
                          className={(settings.noteTint ?? "calm") === value ? "selected" : ""}
                        >
                          <input
                            type="radio"
                            name="noteTint"
                            value={value}
                            checked={(settings.noteTint ?? "calm") === value}
                            onChange={() => {
                              save({ noteTint: value });
                            }}
                          />
                          {t(label)}
                        </label>
                      ))}
                    </div>
                    <p className="field-hint">{t("settings.noteTintHint")}</p>
                  </fieldset>
                )}

                <fieldset className="field">
                  <legend>{t("settings.look")}</legend>
                  {/* Native radios: the arrow keys move between the two, and each choice applies at once. */}
                  <div className="look-cards">
                    {LOOKS.map((look) => (
                      <label
                        key={look}
                        className={app.look === look ? "look-card selected" : "look-card"}
                      >
                        <input
                          type="radio"
                          name="look"
                          value={look}
                          checked={app.look === look}
                          aria-label={t(LOOK_NAMES[look])}
                          aria-describedby={`${hintId}-${look}`}
                          onChange={() => {
                            save({ look });
                          }}
                        />
                        <LookPreview look={look} tint={settings.noteTint ?? "calm"} />
                        <span className="look-name">
                          {t(LOOK_NAMES[look])}
                          {app.look === look && <CheckIcon size={14} />}
                        </span>
                        <span className="look-hint" id={`${hintId}-${look}`}>
                          {t(LOOK_HINTS[look])}
                        </span>
                      </label>
                    ))}
                  </div>
                </fieldset>

                <NoteFontField
                  font={shippedFont(settings.noteFont) ?? "system"}
                  onFont={(noteFont) => {
                    save({ noteFont });
                  }}
                />

                <TextSizeField
                  size={settings.textSize ?? TEXT_SIZE_DEFAULT}
                  language={app.language}
                  onSize={(size) => {
                    setNoteTextSize(size).then(app.applyTextSize, (e: unknown) => {
                      setFailed(settingsError(e));
                    });
                  }}
                />

                <LineNumbersField />
              </>
            )}
            {section === "notes" && (
              <>
                <fieldset className="field">
                  <legend>{t("settings.openStickies")}</legend>
                  <div className="segmented">
                    {STICKY_OPEN.map(({ value, label }) => (
                      <label
                        key={value}
                        className={(settings.openStickies ?? "window") === value ? "selected" : ""}
                      >
                        <input
                          type="radio"
                          name="openStickies"
                          value={value}
                          checked={(settings.openStickies ?? "window") === value}
                          onChange={() => {
                            save({ openStickies: value });
                          }}
                        />
                        {t(label)}
                      </label>
                    ))}
                  </div>
                  <p className="field-hint">{t("settings.openStickiesHint")}</p>
                </fieldset>

                {settings.linkHints !== undefined && (
                  <LinkHintsSection
                    t={t}
                    on={settings.linkHints}
                    ignored={settings.ignoredLinkTitles?.length ?? 0}
                    onChange={(linkHints) => {
                      save({ linkHints });
                    }}
                    onFailed={(e: unknown) => {
                      setFailed(settingsError(e));
                    }}
                  />
                )}

                {settings.lockedMinutes !== undefined && (
                  <LockedSection
                    minutes={settings.lockedMinutes}
                    language={app.language}
                    onMinutes={(minutes) => {
                      lockedSetMinutes(minutes).then(
                        (lockedMinutes) => {
                          setFailed(null);
                          app.applyLockedMinutes(lockedMinutes);
                        },
                        (e: unknown) => {
                          setFailed(settingsError(e));
                        },
                      );
                    }}
                  />
                )}

                <TemplatesSection
                  todayTemplate={settings.todayTemplate ?? "blank"}
                  onTodayTemplate={(todayTemplate) => {
                    save({ todayTemplate });
                  }}
                />

                <SnippetsSection />

                <VersionsSection
                  keepVersions={settings.keepVersions}
                  language={app.language}
                  onKeepVersions={(enabled) => {
                    applyKeepVersions(enabled);
                    setFailed(null);
                  }}
                  onFailed={(e: unknown) => {
                    setFailed(settingsError(e));
                  }}
                />
              </>
            )}
            {section === "colors" && (
              <>
                <fieldset className="field">
                  <legend>{t("settings.newNoteColor")}</legend>
                  <div className="swatches">
                    {/* The radio group alone; the tile beside it is a button of its own. */}
                    <div className="swatch-choices" role="radiogroup">
                      {paletteColors(own, [settings.newNoteColor]).map((color) => (
                        <button
                          key={color}
                          type="button"
                          role="radio"
                          aria-checked={settings.newNoteColor === color}
                          className="swatch"
                          title={colorName(color, names, t)}
                          aria-label={colorName(color, names, t)}
                          style={{ background: swatchColor(color) }}
                          onClick={() => {
                            save({ newNoteColor: color });
                          }}
                        >
                          {settings.newNoteColor === color && <CheckIcon size={14} />}
                        </button>
                      ))}
                    </div>
                    {own.length < MAX_OWN_COLORS && (
                      <button
                        type="button"
                        className="swatch add"
                        title={t("colorPicker.new")}
                        aria-label={t("colorPicker.new")}
                        aria-haspopup="dialog"
                        onClick={() => {
                          openPicker(null);
                        }}
                      >
                        <PlusIcon size={14} />
                      </button>
                    )}
                  </div>
                </fieldset>

                {own.length > 0 && (
                  <fieldset className="field">
                    <legend>{t("settings.ownColors")}</legend>
                    <p className="field-hint">{t("settings.ownColorsHint")}</p>
                    <div className="own-colors">
                      {own.map(({ color, name }) => {
                        const label = colorName(color, names, t);
                        return (
                          <div key={color} className="own-color">
                            <button
                              type="button"
                              className="swatch"
                              data-own-color={color}
                              title={t("settings.ownColorChange", { color: label })}
                              aria-label={t("settings.ownColorChange", { color: label })}
                              aria-haspopup="dialog"
                              style={{ background: swatchColor(color) }}
                              onClick={() => {
                                openPicker(color);
                              }}
                            />
                            <input
                              // A new key after each save, so the field shows what was stored.
                              key={name}
                              type="text"
                              defaultValue={name}
                              placeholder={color}
                              aria-label={t("settings.colorNameOf", { color })}
                              maxLength={MAX_COLOR_NAME_LENGTH}
                              onBlur={(event) => {
                                saveOwnName(color, name, event.currentTarget.value);
                              }}
                              onKeyDown={(event) => {
                                if (endsComposition(event.nativeEvent)) return;
                                if (event.key === "Enter") event.currentTarget.blur();
                              }}
                            />
                            <button
                              type="button"
                              className="icon-button"
                              title={t("settings.ownColorRemove", { color: label })}
                              aria-label={t("settings.ownColorRemove", { color: label })}
                              onClick={() => {
                                removeOwn(color);
                              }}
                            >
                              <CloseIcon size={14} />
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  </fieldset>
                )}
                {picking !== null && (
                  <ColorPicker
                    initial={picking.color ?? undefined}
                    taken={own.map((each) => each.color)}
                    onSave={savePicked}
                    returnFocus={() => paletteTarget(backTo.current)}
                    onClose={() => {
                      setPicking(null);
                    }}
                  />
                )}

                <fieldset className="field">
                  <legend>{t("settings.colorNames")}</legend>
                  <p className="field-hint">{t("settings.colorNamesHint")}</p>
                  <div className="color-names">
                    {NOTE_COLORS.map((color) => (
                      <label key={color} className="color-name">
                        <span
                          className="swatch small"
                          aria-hidden="true"
                          style={{ background: swatchColor(color) }}
                        />
                        <input
                          // A new key after each save, so the field shows what was stored.
                          key={settings.colorNames[color] ?? ""}
                          type="text"
                          defaultValue={settings.colorNames[color] ?? ""}
                          placeholder={t(colorLabelKey(color))}
                          aria-label={t("settings.colorNameOf", { color: t(colorLabelKey(color)) })}
                          maxLength={MAX_COLOR_NAME_LENGTH}
                          onBlur={(event) => {
                            saveName(color, event.currentTarget.value);
                          }}
                          onKeyDown={(event) => {
                            if (endsComposition(event.nativeEvent)) return;
                            if (event.key === "Enter") {
                              event.preventDefault();
                              saveName(color, event.currentTarget.value);
                            }
                          }}
                        />
                      </label>
                    ))}
                  </div>
                </fieldset>
              </>
            )}
            {section === "shortcuts" && (
              <>
                {settings.newNoteShortcut !== undefined && (
                  <GlobalShortcutField
                    title={t("settings.newNoteShortcut")}
                    hint={t("settings.newNoteShortcutHint")}
                    choices={NEW_NOTE_SHORTCUTS}
                    value={settings.newNoteShortcut}
                    state={settings.newNoteShortcutState}
                    labelOf={newNoteShortcutLabel}
                    onChoose={(choice) => {
                      setNewNoteShortcut(choice)
                        .then((view) => {
                          applyShortcut(view);
                          setFailed(null);
                        })
                        .catch((e: unknown) => {
                          setFailed(settingsError(e));
                        });
                    }}
                  />
                )}

                {settings.quickSearchShortcut !== undefined && (
                  <GlobalShortcutField
                    title={t("settings.quickSearchShortcut")}
                    hint={t("settings.quickSearchShortcutHint")}
                    choices={QUICK_SEARCH_SHORTCUTS}
                    value={settings.quickSearchShortcut}
                    state={settings.quickSearchShortcutState}
                    labelOf={quickSearchShortcutLabel}
                    onChoose={(choice) => {
                      setQuickSearchShortcut(choice)
                        .then((view) => {
                          applyShortcut(view);
                          setFailed(null);
                        })
                        .catch((e: unknown) => {
                          setFailed(settingsError(e));
                        });
                    }}
                  />
                )}

                {PLATFORM === "windows" && settings.screenClipShortcut !== undefined && (
                  <GlobalShortcutField
                    title={t("settings.screenClipShortcut")}
                    hint={t("settings.screenClipShortcutHint")}
                    choices={SCREEN_CLIP_SHORTCUTS}
                    value={settings.screenClipShortcut}
                    state={settings.screenClipShortcutState}
                    labelOf={screenClipShortcutLabel}
                    onChoose={(choice) => {
                      setScreenClipShortcut(choice)
                        .then((view) => {
                          applyShortcut(view);
                          setFailed(null);
                        })
                        .catch((e: unknown) => {
                          setFailed(settingsError(e));
                        });
                    }}
                  />
                )}

                {settings.clipboardNoteShortcut !== undefined && (
                  <GlobalShortcutField
                    title={t("settings.clipboardNoteShortcut")}
                    hint={t("settings.clipboardNoteShortcutHint")}
                    choices={CLIPBOARD_NOTE_SHORTCUTS}
                    value={settings.clipboardNoteShortcut}
                    state={settings.clipboardNoteShortcutState}
                    labelOf={clipboardNoteShortcutLabel}
                    onChoose={(choice) => {
                      setClipboardNoteShortcut(choice)
                        .then((view) => {
                          applyShortcut(view);
                          setFailed(null);
                        })
                        .catch((e: unknown) => {
                          setFailed(settingsError(e));
                        });
                    }}
                  />
                )}

                {settings.inboxShortcut !== undefined && (
                  <GlobalShortcutField
                    title={t("settings.inboxShortcut")}
                    hint={t("settings.inboxShortcutHint")}
                    choices={INBOX_SHORTCUTS}
                    value={settings.inboxShortcut}
                    state={settings.inboxShortcutState}
                    labelOf={inboxShortcutLabel}
                    onChoose={(choice) => {
                      setInboxShortcut(choice)
                        .then((view) => {
                          applyShortcut(view);
                          setFailed(null);
                        })
                        .catch((e: unknown) => {
                          setFailed(settingsError(e));
                        });
                    }}
                  />
                )}
              </>
            )}
            {section === "dictation" && <DictationSettings language={app.language} />}
            {section === "connections" && (
              <>
                <DriveSyncSection language={app.language} />

                <FamilySection />

                <ChatSection />
              </>
            )}
          </div>
        </div>
      </div>
    </>
  );
}

/** Withdraws every agreement to send notes elsewhere (ADR 0050). */
function ChatSection() {
  const t = useT();
  const titleId = useId();
  const [said, setSaid] = useState<"chat.resetDone" | "error.failed" | null>(null);
  return (
    <section className="field" aria-labelledby={titleId}>
      <span id={titleId}>{t("chat.title")}</span>
      <p className="field-hint">{t("chat.resetConsentsHint")}</p>
      <button
        type="button"
        className="secondary-button"
        onClick={() => {
          resetChatConsents().then(
            () => {
              setSaid("chat.resetDone");
            },
            () => {
              setSaid("error.failed");
            },
          );
        }}
      >
        {t("chat.resetConsents")}
      </button>
      <p className="field-hint" role="status">
        {said === null ? "" : t(said)}
      </p>
    </section>
  );
}

/** How often "Last synced" is told again: often enough for "just now" not to linger. */
const SYNC_TIME_REFRESH_MS = 30_000;

function DriveSyncIcon({ tone }: { tone: DriveSyncTone }) {
  if (tone === "synced") return <CloudCheckIcon />;
  if (tone === "problem") return <AlertIcon />;
  return <InfoIcon />;
}

/**
 * Where syncing through Hangar Drive stands, in one sentence; away entirely without Hangar Drive.
 * Only the sentence is a live region: the ticking time under it is not read aloud each minute.
 */
export function DriveSyncSection({ language }: { language: Language }) {
  const t = useT();
  const view = useDriveSync();
  const titleId = useId();
  const [now, setNow] = useState(() => Date.now());
  const lastSync = view.phase === "active" ? (view.lastSyncMs ?? null) : null;

  useEffect(() => {
    // A sync newer than `now` reads as "now" until the next tick (relativeTime clamps it).
    if (lastSync === null) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, SYNC_TIME_REFRESH_MS);
    return () => {
      window.clearInterval(timer);
    };
  }, [lastSync]);

  const sentence = driveSyncText(view);
  if (sentence === null) return null;
  const tone = driveSyncTone(view);
  return (
    <div className="field drive-sync" role="group" aria-labelledby={titleId}>
      <span id={titleId}>{t("drive.title")}</span>
      <div className={`drive-status drive-status-${tone}`}>
        <span className="drive-status-icon">
          <DriveSyncIcon tone={tone} />
        </span>
        <span className="drive-status-text">
          <span role="status">{t(sentence)}</span>
          {lastSync !== null && (
            <span className="drive-status-when">
              {t("drive.lastSync", { time: relativeTime(lastSync, now, language) })}
            </span>
          )}
        </span>
      </div>
    </div>
  );
}

/** A small drawing of a look, in the colors of the current theme; decoration only. */
function LookPreview({ look, tint }: { look: Look; tint: NoteTint }) {
  return (
    <span className={`look-preview look-preview-${look}`} aria-hidden="true">
      {look === "paper" && (
        <>
          <i className="lp-card lp-lemon" />
          <i className="lp-card lp-sky" />
          <i className="lp-card lp-rose" />
          <i className="lp-card lp-mint" />
        </>
      )}
      {look === "hangar" && (
        <>
          <span className="lp-side">
            <i className="lp-line" />
            <i className="lp-line short" />
            <i className="lp-line" />
          </span>
          <span className="lp-list">
            <i className="lp-row lp-lemon" />
            <i className="lp-row lp-sky" />
            <i className="lp-row lp-mint" />
          </span>
          <span className={tint === "full" ? "lp-page lp-tinted" : "lp-page lp-calm"}>
            <i className="lp-line wide" />
            <i className="lp-line" />
          </span>
        </>
      )}
    </span>
  );
}
