// The line of a sticky note about a pasted image (ADR 0038): why it was not taken, or that it was
// scaled down. It goes by itself after a while and at the next keystroke, since nothing in the note
// is lost.

import { useCallback, useEffect, useState } from "react";

import type { MessageKey } from "./i18n";

export const IMAGE_NOTICE_MS = 8000;

export interface ImageNotice {
  key: MessageKey | null;
  show: (key: MessageKey) => void;
  clear: () => void;
}

export function useImageNotice(): ImageNotice {
  // An object per notice, so the same line shown again stays its full time.
  const [notice, setNotice] = useState<{ key: MessageKey } | null>(null);
  useEffect(() => {
    if (notice === null) return;
    const timer = window.setTimeout(() => {
      setNotice(null);
    }, IMAGE_NOTICE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [notice]);
  const show = useCallback((key: MessageKey) => {
    setNotice({ key });
  }, []);
  const clear = useCallback(() => {
    setNotice(null);
  }, []);
  return { key: notice?.key ?? null, show, clear };
}
