// The word in a sticky note's header that its text is not on disk yet, though a save should be
// long through (stickyCalm.ts says when). It stays for as long as that is so, at rest and with the
// tools in sight; in a narrow note only its sign fits beside the buttons (styles.css). A failed
// save has a notice of its own.

import { useT } from "./i18n";
import { AlertIcon } from "./icons";

export function UnsavedMark() {
  const t = useT();
  const text = t("notes.unsaved");
  return (
    <span className="note-head-unsaved" role="status" title={text} data-tauri-drag-region>
      <AlertIcon size={14} />
      <span className="note-head-unsaved-text" data-tauri-drag-region>
        {text}
      </span>
    </span>
  );
}
