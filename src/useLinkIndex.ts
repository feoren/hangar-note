// The titles to offer as links, built anew only when they or the settings change.

import { useMemo } from "react";

import type { LinkTarget, SettingsView } from "./api";
import { UNTITLED_TITLES } from "./i18n";
import { buildLinkIndex, type LinkIndex } from "./linkSuggest";

export function useLinkIndex(
  targets: readonly LinkTarget[] | null,
  settings: Pick<SettingsView, "linkHints" | "ignoredLinkTitles"> | null,
): LinkIndex | null {
  const on = settings?.linkHints === true;
  const ignored = settings?.ignoredLinkTitles;
  return useMemo(
    () =>
      !on || targets === null
        ? null
        : buildLinkIndex(
            targets.map((target) => target.title),
            ignored ?? [],
            UNTITLED_TITLES,
          ),
    [on, targets, ignored],
  );
}
