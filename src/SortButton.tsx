// The quiet button that names the list's order and opens the menu to change it (ADR 0061).

import { ChevronDownIcon } from "./icons";
import type { NotesModel } from "./useNotesArea";

export function SortButton({ m }: { m: NotesModel }) {
  const { t } = m;
  const current = t(m.listSort === "changed" ? "list.sortChanged" : "list.sortTitle");
  const label = `${t("list.sort")}: ${current}`;
  return (
    <button
      type="button"
      className="link-button list-sort"
      aria-label={label}
      title={label}
      aria-haspopup="menu"
      aria-expanded={m.menuOpen("sort")}
      onClick={(event) => {
        m.toggleMenu("sort", event);
      }}
    >
      <span>{current}</span>
      <ChevronDownIcon size={12} />
    </button>
  );
}
