// Settings every window shares: language, theme and the tray texts. Each window reads its view of
// them from the backend and reads it again on every `settings-changed` event; "All notes" is the
// only window that changes them.

import { useCallback, useEffect, useLayoutEffect, useMemo, useState } from "react";

import {
  getSettings,
  onSettingsChanged,
  setTrayLabels,
  type AnySettingsView,
  type Settings,
  type SettingsView,
  type ClipboardNoteShortcutView,
  type ScreenClipShortcutView,
  type InboxShortcutView,
  type QuickSearchShortcutView,
  type ShortcutView,
  type ThemeSetting,
  type TrayLabels,
} from "./api";
import { accentOf, appearancePair, applyAppearance } from "./appearance";
import type { Theme } from "./colors";
import { applyDensity, densityOf } from "./density";
import { DEFAULT_LOOK, lookOf, type Look } from "./looks";
import {
  createTranslator,
  detectLanguage,
  isLanguage,
  loadDictionary,
  type Language,
  type Translate,
} from "./i18n";

export function resolveTheme(setting: ThemeSetting, systemDark: boolean): Theme {
  if (setting !== "system") return setting;
  return systemDark ? "dark" : "light";
}

/**
 * The theme the sidebar's switch saves: the opposite of the one shown, always chosen outright, so
 * it overrides "Same as system" (the settings page still offers that).
 */
export function toggledTheme(shown: Theme): ThemeSetting {
  return shown === "dark" ? "light" : "dark";
}

export function resolveLanguage(setting: Language | null, systemTag: string | undefined): Language {
  return setting !== null && isLanguage(setting) ? setting : detectLanguage(systemTag);
}

export function trayLabels(t: Translate): TrayLabels {
  return {
    allNotes: t("tray.allNotes"),
    newNote: t("tray.newNote"),
    today: t("tray.today"),
    screenClip: t("screenClip.menu"),
    showAll: t("tray.showAll"),
    arrange: t("tray.arrange"),
    deskSets: t("sets.title"),
    inbox: t("inbox.tray"),
    quit: t("tray.quit"),
    tooltip: t("app.name"),
    untitled: t("notes.untitled"),
    // The backend puts the version in for `{version}`.
    installUpdate: t("update.install"),
  };
}

/**
 * The settings to save: the shown ones with `change` applied. The settings page and the sidebar
 * (a color's name) both save through it, so neither drops what the other set.
 */
export function settingsWith(view: Settings, look: Look, change: Partial<Settings>): Settings {
  return {
    language: view.language,
    theme: view.theme,
    newNoteColor: view.newNoteColor,
    colorNames: view.colorNames,
    look,
    // Left out while the backend sent none, so an older one is not handed a field it lacks.
    ...(view.todayTemplate === undefined ? {} : { todayTemplate: view.todayTemplate }),
    ...(view.noteFont === undefined ? {} : { noteFont: view.noteFont }),
    ...(view.openStickies === undefined ? {} : { openStickies: view.openStickies }),
    ...(view.listLines === undefined ? {} : { listLines: view.listLines }),
    ...(view.linkHints === undefined ? {} : { linkHints: view.linkHints }),
    ...(view.listPictures === undefined ? {} : { listPictures: view.listPictures }),
    ...(view.noteTint === undefined ? {} : { noteTint: view.noteTint }),
    ...(view.density === undefined ? {} : { density: view.density }),
    ...(view.reminders === undefined ? {} : { reminders: view.reminders }),
    ...(view.reminderTime === undefined ? {} : { reminderTime: view.reminderTime }),
    ...(view.lightAppearance === undefined ? {} : { lightAppearance: view.lightAppearance }),
    ...(view.darkAppearance === undefined ? {} : { darkAppearance: view.darkAppearance }),
    ...(view.accent === undefined ? {} : { accent: view.accent }),
    // Without it the backend would take the introduction as over.
    ...(view.intro === undefined ? {} : { intro: view.intro }),
    ...change,
  };
}

/**
 * `current` with the settings the backend saved. It leaves an empty palette out (the file has no
 * such field), so a missing one empties it here too.
 */
export function withSaved<S extends AnySettingsView>(current: S, saved: Settings): S {
  return { ...current, ownColors: [], ...saved };
}

const DARK_QUERY = "(prefers-color-scheme: dark)";

function systemPrefersDark(): boolean {
  return typeof window !== "undefined" && window.matchMedia(DARK_QUERY).matches;
}

/** `View` is what the window's settings hold: all of them in the notes area. */
export interface AppSettings<View extends AnySettingsView = SettingsView> {
  /** `null` until the backend answered. */
  settings: View | null;
  /** The settings are known and the dictionary of their language has loaded. */
  ready: boolean;
  theme: Theme;
  /** The chosen look; a value this version does not know (an old "calm" too) is `hangar`. */
  look: Look;
  language: Language;
  t: Translate;
  /** The settings as the backend saved them, after a change in this window. */
  applySaved: (saved: Settings) => void;
  applyAutostart: (enabled: boolean) => void;
  /** A key combination for the whole system as the backend stored and registered it. */
  applyShortcut: (
    view:
      | ShortcutView
      | QuickSearchShortcutView
      | ClipboardNoteShortcutView
      | ScreenClipShortcutView
      | InboxShortcutView,
  ) => void;
  /** The automatic update check as the backend stored it. */
  applyUpdateChecks: (enabled: boolean) => void;
  /** Keeping earlier versions as the backend stored it (ADR 0019). */
  applyKeepVersions: (enabled: boolean) => void;
  /** After how many minutes the locked notes lock, as stored (ADR 0053). */
  applyLockedMinutes: (minutes: number) => void;
  /** The size of the notes' text as the backend took it (ADR 0042). */
  applyTextSize: (size: number) => void;
}

export function useAppSettings(): AppSettings<AnySettingsView> {
  const [settings, setSettingsState] = useState<AnySettingsView | null>(null);
  const [systemDark, setSystemDark] = useState(systemPrefersDark);

  useEffect(() => {
    let cancelled = false;
    // Only the answer to the newest read counts: an older one may arrive after it.
    let asked = 0;
    const read = () => {
      const mine = ++asked;
      return getSettings().then((value) => {
        if (!cancelled && mine === asked) setSettingsState(value);
      });
    };
    read().catch(() => {
      // Without the backend (a plain browser) the defaults apply.
      if (!cancelled) {
        setSettingsState(
          (current) =>
            current ?? {
              language: null,
              theme: "system",
              newNoteColor: "lemon",
              colorNames: {},
              look: DEFAULT_LOOK,
              autostart: false,
            },
        );
      }
    });
    const unlisten = onSettingsChanged(() => {
      // A failed read keeps what is shown.
      void read().catch(() => null);
    }).catch(() => null);
    const media = window.matchMedia(DARK_QUERY);
    const follow = (event: MediaQueryListEvent) => {
      setSystemDark(event.matches);
    };
    media.addEventListener("change", follow);
    return () => {
      cancelled = true;
      media.removeEventListener("change", follow);
      void unlisten.then((stop) => stop?.());
    };
  }, []);

  const theme = resolveTheme(settings?.theme ?? "system", systemDark);
  const wanted = resolveLanguage(
    settings?.language ?? null,
    typeof navigator === "undefined" ? undefined : navigator.language,
  );
  // The language shown: the wanted one once its dictionary has loaded. Until then the window
  // stays on the language it showed (at the start: nothing, see `ready`), never half translated.
  // It starts empty even when the system's language has loaded: the setting may name another.
  const [shown, setShown] = useState<Language | null>(null);
  const known = settings !== null;
  useEffect(() => {
    if (!known) return;
    let live = true;
    void loadDictionary(wanted)
      .catch(() => null)
      .then(() => {
        // A chunk that failed to load leaves the texts English rather than the window empty.
        if (live) setShown(wanted);
      });
    return () => {
      live = false;
    };
  }, [wanted, known]);
  const language = shown ?? wanted;
  const ready = known && shown !== null;
  const t = useMemo(() => createTranslator(language), [language]);
  const look = lookOf(settings?.look);

  const appearance = appearancePair(settings ?? {})[theme];
  const accent = accentOf(settings ?? {});
  // Before the paint, so no window ever shows a frame in the colors it had before.
  useLayoutEffect(() => {
    applyAppearance(appearance, accent);
  }, [appearance, accent]);

  // Only the notes area has the list and the sidebar, and only its view holds the choice.
  const density = densityOf(settings && "density" in settings ? settings.density : undefined);
  useLayoutEffect(() => {
    applyDensity(density);
  }, [density]);

  useEffect(() => {
    document.documentElement.lang = language;
    // Every window asks; while the notes area exists, the backend answers a sticky note
    // `not-allowed` (the notes area sets the labels). Nothing to tell the person either way.
    if (ready) void setTrayLabels(trayLabels(t)).catch(() => null);
  }, [language, t, ready]);

  const applySaved = useCallback((saved: Settings) => {
    setSettingsState((current) => (current ? withSaved(current, saved) : current));
  }, []);
  const applyAutostart = useCallback((enabled: boolean) => {
    setSettingsState((current) => (current ? { ...current, autostart: enabled } : current));
  }, []);

  const applyShortcut = useCallback(
    (
      view:
        | ShortcutView
        | QuickSearchShortcutView
        | ClipboardNoteShortcutView
        | ScreenClipShortcutView
        | InboxShortcutView,
    ) => {
      setSettingsState((current) => (current ? { ...current, ...view } : current));
    },
    [],
  );

  const applyUpdateChecks = useCallback((enabled: boolean) => {
    setSettingsState((current) => (current ? { ...current, updateChecks: enabled } : current));
  }, []);

  const applyKeepVersions = useCallback((enabled: boolean) => {
    setSettingsState((current) => (current ? { ...current, keepVersions: enabled } : current));
  }, []);

  const applyLockedMinutes = useCallback((minutes: number) => {
    setSettingsState((current) => (current ? { ...current, lockedMinutes: minutes } : current));
  }, []);

  const applyTextSize = useCallback((size: number) => {
    setSettingsState((current) => (current ? { ...current, textSize: size } : current));
  }, []);

  return {
    settings,
    ready,
    theme,
    look,
    language,
    t,
    applySaved,
    applyAutostart,
    applyShortcut,
    applyUpdateChecks,
    applyKeepVersions,
    applyLockedMinutes,
    applyTextSize,
  };
}
