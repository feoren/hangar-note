// The menu of the settings, as in Hangar's: one tab per section, beside the content or, in a
// narrow window, in rows above it. The arrows move and choose at once; only the chosen tab is in
// the Tab order.

import { useT } from "./i18n";
import { SECTION_NAMES, sectionForKey, type SettingsSection } from "./settingsSections";

export function SettingsTabs({
  id,
  sections,
  section,
  onSection,
}: {
  /** Starts the ids of the tabs and of the panel they control. */
  id: string;
  sections: readonly SettingsSection[];
  section: SettingsSection;
  onSection: (section: SettingsSection) => void;
}) {
  const t = useT();
  return (
    <div
      className="settings-tabs"
      role="tablist"
      aria-orientation="vertical"
      aria-label={t("settings.sections")}
      onKeyDown={(event) => {
        if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;
        const next = sectionForKey(sections, section, event.key);
        if (next === null) return;
        event.preventDefault();
        event.currentTarget.querySelector<HTMLElement>(`[data-section="${next}"]`)?.focus();
        onSection(next);
      }}
    >
      {sections.map((each) => {
        const selected = each === section;
        return (
          <button
            key={each}
            type="button"
            role="tab"
            id={`${id}-tab-${each}`}
            className="settings-tab"
            data-section={each}
            aria-selected={selected}
            aria-controls={selected ? `${id}-panel` : undefined}
            tabIndex={selected ? 0 : -1}
            onClick={() => {
              onSection(each);
            }}
          >
            {t(SECTION_NAMES[each])}
          </button>
        );
      })}
    </div>
  );
}
