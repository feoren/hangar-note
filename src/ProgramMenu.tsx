// "Show only with one program" in a sticky note's menu (ADR 0052): the programs with an open
// window, asked for when the list is opened. Which one is in front is the backend's matter.

import { useState } from "react";

import { openPrograms, type OpenProgram } from "./api";
import type { Translate } from "./i18n";
import { CheckIcon } from "./icons";

export function ProgramMenu({
  t,
  pinned,
  onPick,
}: {
  t: Translate;
  /** The program file the note is pinned to, `null` when it always shows. */
  pinned: string | null;
  onPick: (file: string | null) => void;
}) {
  const [open, setOpen] = useState(false);
  /** `null` while the list is asked for. */
  const [programs, setPrograms] = useState<readonly OpenProgram[] | null>(null);

  const toggle = () => {
    if (!open) {
      setPrograms(null);
      void openPrograms()
        .catch(() => [])
        .then(setPrograms);
    }
    setOpen(!open);
  };

  // The pinned program stays choosable while it is not running.
  const offered =
    programs === null || pinned === null || programs.some((each) => each.file === pinned)
      ? programs
      : [{ file: pinned, name: pinned.replace(/\.exe$/, "") }, ...programs];

  const choice = (file: string | null, name: string) => (
    <button
      key={file ?? ""}
      type="button"
      role="menuitemradio"
      aria-checked={pinned === file}
      className="menu-item"
      onClick={() => {
        onPick(file);
      }}
    >
      <span className="menu-check">{pinned === file && <CheckIcon size={14} />}</span>
      <span className="menu-label">{name}</span>
    </button>
  );

  return (
    <>
      <button
        type="button"
        role="menuitem"
        className="menu-item"
        aria-expanded={open}
        title={t("program.hint")}
        onClick={toggle}
      >
        <span className="menu-check">{pinned !== null && <CheckIcon size={14} />}</span>
        {t("program.menu")}
      </button>
      {open && (
        <div className="menu-programs" role="group" aria-label={t("program.menu")}>
          {choice(null, t("program.always"))}
          {offered?.map((program) => choice(program.file, program.name))}
          {offered?.length === 0 && <p className="menu-heading">{t("program.none")}</p>}
          {offered === null && (
            <p className="menu-heading" role="status">
              {t("program.loading")}
            </p>
          )}
        </div>
      )}
    </>
  );
}
