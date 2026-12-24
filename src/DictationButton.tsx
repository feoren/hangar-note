// The microphone button beside a note's format bar (ADR 0049): press to record, press again to
// write. Only while dictation is on; a held key alone nobody would find.

import { useT } from "./i18n";
import { MicrophoneIcon } from "./icons";
import { dictationKeyName } from "./shortcuts";
import { dictation, useDictationView } from "./useDictation";

export function DictationButton({ className = "footer-switch" }: { className?: string }) {
  const t = useT();
  const { prefs, mode } = useDictationView();
  if (!prefs.enabled) return null;
  const recording = mode === "recording";
  const label = t(recording ? "dictation.stop" : "dictation.button");
  return (
    <button
      type="button"
      className={`${className} dictation-button`}
      aria-label={label}
      aria-pressed={recording}
      title={`${label}\n${t("dictation.holdHint", { key: dictationKeyName(prefs.key, t, true) })}`}
      disabled={mode === "transcribing"}
      // Keeps the focus (and the selection) in the editor.
      onMouseDown={(event) => {
        event.preventDefault();
      }}
      onClick={() => {
        dictation.toggle();
      }}
    >
      <MicrophoneIcon size={14} />
    </button>
  );
}
