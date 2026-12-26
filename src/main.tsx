import "./styles.css";
import "./density.css";

import { getCurrentWindow } from "@tauri-apps/api/window";
import { lazy, StrictMode, Suspense } from "react";
import { createRoot } from "react-dom/client";

import { isNotesAreaSettings } from "./api";
import { useAppSettings } from "./appSettings";
import { allColorNames } from "./colors";
import { installBrowserGuard } from "./browserGuard";
import { reuseRoot } from "./hotRoot";
import { restoreSession } from "./hubSession";
import { DictationHost } from "./DictationHost";
import { I18nContext } from "./i18n";
import { NoteTextControls } from "./NoteTextControls";

// The backend opens every window with the same URL; the label picks the view (windows.rs): `hub`
// is the notes area, `note-<scope>-<id>` one sticky note, `shared-note-<n>` one shared project
// note on the desktop (ADR 0021 and 0022), `locked-note-<n>` one locked note (ADR 0053), `search` the quick search (ADR 0017). Each view loads
// only its own code.
const NotesArea = lazy(() =>
  import("./NotesArea").then((module) => ({ default: module.NotesArea })),
);
const SharedNoteWindow = lazy(() =>
  import("./SharedNoteWindow").then((module) => ({ default: module.SharedNoteWindow })),
);
const LockedNoteWindow = lazy(() =>
  import("./LockedNoteWindow").then((module) => ({ default: module.LockedNoteWindow })),
);
const SearchRoot = lazy(() =>
  import("./SearchWindow").then((module) => ({ default: module.SearchRoot })),
);

const NOTE_PREFIX = "note-";
const SHARED_NOTE_PREFIX = "shared-note-";
const LOCKED_NOTE_PREFIX = "locked-note-";
const SEARCH_LABEL = "search";

function windowLabel(): string {
  try {
    return getCurrentWindow().label;
  } catch {
    // A plain browser (layout checks) has no Tauri window.
    return "hub";
  }
}

const label = windowLabel();
const sharedSticky = label.startsWith(SHARED_NOTE_PREFIX);
const lockedSticky = label.startsWith(LOCKED_NOTE_PREFIX);
const sticky = label.startsWith(NOTE_PREFIX) || sharedSticky || lockedSticky;
const search = label === SEARCH_LABEL;
document.documentElement.dataset.window = sticky ? "note" : search ? "search" : "hub";

// A sticky note asks for its view at once, not only after the settings and their texts.
const noteView = label.startsWith(NOTE_PREFIX) ? import("./NoteWindow") : null;
const NoteWindow = lazy(() =>
  (noteView ?? import("./NoteWindow")).then((module) => ({ default: module.NoteWindow })),
);

function Root() {
  const app = useAppSettings();
  // Nothing until the settings and their language's texts are known, so the window never shows
  // the wrong theme or language.
  if (!app.settings || !app.ready) return null;
  // Its window has none of the commands of other notes: no dictation, no changing the text size.
  if (lockedSticky) {
    return (
      <I18nContext.Provider value={app.t}>
        <Suspense fallback={null}>
          <LockedNoteWindow
            label={label}
            theme={app.theme}
            look={app.look}
            font={app.settings.noteFont}
            size={app.settings.textSize}
          />
        </Suspense>
      </I18nContext.Provider>
    );
  }
  return (
    <I18nContext.Provider value={app.t}>
      <NoteTextControls
        language={app.language}
        font={app.settings.noteFont}
        size={app.settings.textSize}
        onSaved={app.applyTextSize}
      />
      <DictationHost />
      <Suspense fallback={null}>
        {sharedSticky ? (
          <SharedNoteWindow
            label={label}
            theme={app.theme}
            colorNames={allColorNames(app.settings.colorNames ?? {}, app.settings.ownColors ?? [])}
            ownColors={app.settings.ownColors ?? []}
            look={app.look}
            language={app.language}
          />
        ) : sticky ? (
          <NoteWindow
            label={label}
            theme={app.theme}
            colorNames={allColorNames(app.settings.colorNames ?? {}, app.settings.ownColors ?? [])}
            ownColors={app.settings.ownColors ?? []}
            look={app.look}
            language={app.language}
          />
        ) : isNotesAreaSettings(app.settings) ? (
          <NotesArea app={{ ...app, settings: app.settings }} />
        ) : null}
      </Suspense>
    </I18nContext.Provider>
  );
}

const container = document.getElementById("root");
if (!container) throw new Error("Element #root missing in index.html");

const removeGuard = installBrowserGuard(window, { blockBrowserKeys: import.meta.env.PROD });
import.meta.hot?.dispose(removeGuard);

// The notes area first reads what an earlier one of this run left (its level, filters and open
// note), so its first render starts there; a sticky note has nothing to read. The quick search
// has a root of its own: it reads only its look, never the whole settings (its capability).
void (sticky || search ? Promise.resolve() : restoreSession()).finally(() => {
  reuseRoot(import.meta.hot?.data, () => createRoot(container)).render(
    <StrictMode>
      {search ? (
        <Suspense fallback={null}>
          <SearchRoot />
        </Suspense>
      ) : (
        <Root />
      )}
    </StrictMode>,
  );
});
