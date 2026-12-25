// The way out of the focus mode with the mouse (ADR 0063): one button at the top right of the note,
// where its tools stand otherwise. It is part of each head, so it is inside paper's modal sheet and
// takes its place in the head's row beside "Not saved".

import { CollapseIcon } from "./icons";
import { focusShortcutLabel } from "./shortcuts";
import { PLATFORM, type NotesModel } from "./useNotesArea";

export function FocusLeave({ m }: { m: Pick<NotesModel, "t" | "focusMode" | "setFocusMode"> }) {
  const { t } = m;
  if (!m.focusMode) return null;
  return (
    <button
      type="button"
      className="icon-button focus-leave"
      aria-label={t("focus.leave")}
      title={`${t("focus.leave")}\n${focusShortcutLabel(PLATFORM, t)}, ${t("key.escape")}`}
      onClick={() => {
        m.setFocusMode(false);
      }}
    >
      <CollapseIcon />
    </button>
  );
}
