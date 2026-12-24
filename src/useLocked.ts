// The locked notes of this window (ADR 0053): one `LockedArea` for as long as the notes area
// lives, listening to the backend before it asks for anything.

import { useEffect, useState } from "react";
import { flushSync } from "react-dom";

import { UNTITLED_TITLES, type Translate } from "./i18n";
import * as lockedApi from "./lockedApi";
import { LockedArea, type PlainSide } from "./lockedArea";
import { dictation } from "./useDictation";

const HUB = "hub";

interface Options extends PlainSide {
  t: Translate;
  /** The page is what the notes area shows. */
  shown: boolean;
}

export function useLocked({ t, shown, onPlainChanged, releasePlain }: Options): LockedArea {
  const [area] = useState(
    () =>
      new LockedArea(lockedApi, {
        commit: flushSync,
        forget: () => {
          dictation.discard();
          dictation.dismissKept();
        },
        untitledTitles: UNTITLED_TITLES,
      }),
  );
  useEffect(() => {
    area.connect({ onPlainChanged, releasePlain });
  });

  useEffect(() => {
    let live = true;
    // The cover comes first: without its listener nothing of the locked notes is asked for.
    const listeners = [
      lockedApi.onLockedCover(HUB, area.cover),
      lockedApi.onLockedChanged(HUB, () => void area.refresh()),
    ];
    void Promise.all(listeners)
      .then(() => (live ? area.start() : undefined))
      .catch(() => null);
    return () => {
      live = false;
      for (const listening of listeners) {
        void listening
          .then((stop) => {
            stop();
          })
          .catch(() => null);
      }
    };
  }, [area]);

  useEffect(() => {
    void lockedApi
      .lockedSetNames(t("sharedNotes.otherVersion"), t("notes.untitled"))
      .catch(() => null);
  }, [t]);

  // Without a cleanup on purpose: the backend itself ends what a closed window leaves behind.
  useEffect(() => {
    if (shown) void area.show();
    else area.hide();
  }, [area, shown]);

  return area;
}
