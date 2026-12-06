// "Update" at the top right of the notes (updatePill.ts): one click installs the waiting update.
// The backend saves every note first and answers `not-saved` when one would not save; that answer
// and every other one arrive as the update's state, which the notice place tells (useNotesArea).
// While the installation runs the pill turns into an outline with a soft light passing through it,
// since the download reports no progress. Where the notes are narrow, the pill keeps only an icon
// (styles.css); its word stays for screen readers and in the tooltip.
//
// Busy, the pill is `aria-disabled` rather than `disabled`: a disabled button drops the keyboard
// focus onto the page, and the person who pressed Enter would have to find their place again.

import { useRef, useState } from "react";

import { installUpdate } from "./api";
import { useT } from "./i18n";
import { UpdateIcon } from "./icons";
import { useUpdate } from "./update";
import { updatePill, updatePillHint } from "./updatePill";

export function UpdatePillButton() {
  const t = useT();
  const view = useUpdate();
  const [busy, setBusy] = useState(false);
  // A second click can come before the first one's state is drawn: the ref holds it at once.
  const calling = useRef(false);
  const pill = updatePill(view);
  if (pill === null) return null;
  const hint = updatePillHint(pill, t);
  const label = t("update.pill");
  const inactive = pill.installing || busy;

  const install = () => {
    if (inactive || calling.current) return;
    calling.current = true;
    setBusy(true);
    // Answers only when nothing was installed; the state and its sentence come with the event.
    installUpdate()
      .catch(() => null)
      .finally(() => {
        calling.current = false;
        setBusy(false);
      });
  };

  return (
    <button
      type="button"
      className={pill.installing ? "update-pill installing" : "update-pill"}
      title={hint}
      aria-label={`${label}: ${hint}`}
      aria-disabled={inactive ? true : undefined}
      onClick={install}
    >
      {pill.installing && <span className="update-pill-fill" aria-hidden="true" />}
      <span className="update-pill-icon">
        <UpdateIcon size={14} />
      </span>
      <span className="update-pill-label">{label}</span>
    </button>
  );
}
