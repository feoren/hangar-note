// The introduction (ADR 0064): three steps, each with a button that does it. It stands where the
// empty state stands, never over the notes; Help brings it back in a dialog the person asked for.

import type { ReactNode } from "react";

import { DesktopIcon, PlusIcon, SearchIcon } from "./icons";
import { HelpDialog } from "./KeysDialog";
import { SharedGroup } from "./SharedGroup";
import { paletteShortcutLabels } from "./shortcuts";
import { PLATFORM, type NotesModel } from "./useNotesArea";

/** `act` wraps every step's action, so a dialog can make way first. */
function IntroSteps({
  m,
  openPalette,
  act = (run) => {
    run();
  },
}: {
  m: NotesModel;
  openPalette: () => void;
  act?: (run: () => void) => void;
}) {
  const { t } = m;
  const steps: {
    id: string;
    title: string;
    text: string;
    button: string;
    icon: ReactNode;
    disabled: boolean;
    run: () => void;
  }[] = [
    {
      id: "new",
      title: t("intro.write"),
      text: t("intro.writeText"),
      button: t("notes.new"),
      icon: <PlusIcon size={14} />,
      disabled: !m.canCreate,
      run: m.newNote,
    },
    {
      id: "sticky",
      title: t("intro.desktop"),
      text: t("intro.desktopText"),
      button: t("intro.desktopDo"),
      icon: <DesktopIcon size={14} />,
      disabled: !m.canCreate,
      run: m.newStickyNote,
    },
    {
      id: "find",
      title: t("intro.find", { keys: paletteShortcutLabels(PLATFORM, t).short }),
      text: t("intro.findText"),
      button: t("palette.open"),
      icon: <SearchIcon size={14} />,
      disabled: false,
      run: openPalette,
    },
  ];
  return (
    <ol className="intro-steps">
      {steps.map((step, index) => (
        <li key={step.id} className="intro-step">
          <span className="intro-number" aria-hidden="true">
            {index + 1}
          </span>
          <div className="intro-words">
            <h3>{step.title}</h3>
            <p>{step.text}</p>
          </div>
          <button
            type="button"
            className={index === 0 ? "primary-button" : "secondary-button"}
            data-focus-id={step.id}
            disabled={step.disabled}
            onClick={() => {
              act(step.run);
            }}
          >
            {step.icon}
            {step.button}
          </button>
        </li>
      ))}
    </ol>
  );
}

/** In place of the empty state. `extras`: the ways in the list beside it does not offer already. */
export function Intro({
  m,
  openPalette,
  extras = true,
}: {
  m: NotesModel;
  openPalette: () => void;
  extras?: boolean;
}) {
  const { t } = m;
  return (
    <section className="intro" aria-labelledby="intro-title">
      <h2 id="intro-title">{t("intro.title")}</h2>
      <IntroSteps m={m} openPalette={openPalette} />
      <div className="intro-foot">
        <button type="button" className="ghost-button" onClick={m.skipIntro}>
          {t("intro.skip")}
        </button>
        {extras && (
          <button type="button" className="link-button import-hint" onClick={m.openImport}>
            {t("import.hint")}
          </button>
        )}
      </div>
      {extras && <SharedGroup m={m} />}
    </section>
  );
}

/** Help's "First steps". */
export function IntroDialog({
  m,
  openPalette,
  onClose,
}: {
  m: NotesModel;
  openPalette: () => void;
  onClose: () => void;
}) {
  return (
    <HelpDialog t={m.t} title={m.t("intro.title")} wide onClose={onClose}>
      <IntroSteps
        m={m}
        openPalette={openPalette}
        act={(run) => {
          onClose();
          // Once the dialog is gone and has given the focus back, or it would take it again.
          requestAnimationFrame(run);
        }}
      />
    </HelpDialog>
  );
}
