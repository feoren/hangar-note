// "Update" in the sidebar's head or at the top right of the notes (updatePill.ts, updatePlace.ts):
// one click installs the waiting update.
// The backend saves every note first and answers `not-saved` when one would not save; that answer
// and every other one arrive as the update's state, which the notice place tells (useNotesArea).
// While the installation runs the pill turns into an outline with a soft light passing through it,
// since the download reports no progress. Where the notes are narrow, the pill keeps only an icon
// (styles.css), and so it does in the sidebar where its word would cut the app's name (measured,
// since the word is twice as long in some languages); the word stays for screen readers and in the
// tooltip.
//
// Busy, the pill is `aria-disabled` rather than `disabled`: a disabled button drops the keyboard
// focus onto the page, and the person who pressed Enter would have to find their place again.

import { useContext, useLayoutEffect, useRef, useState } from "react";

import { installUpdate } from "./api";
import { useT } from "./i18n";
import { UpdateIcon } from "./icons";
import { useUpdate } from "./update";
import { pillWordFits, updatePill, updatePillHint } from "./updatePill";
import { UpdatePlaceContext, type UpdatePlace } from "./updatePlace";

/** The natural width of an element's content, also while it is cut or hidden from view. */
function contentWidth(element: Element | null): number {
  if (element === null) return 0;
  const range = document.createRange();
  range.selectNodeContents(element);
  return range.getBoundingClientRect().width;
}

/** Whether the pill in the sidebar's head has room for its word beside the app's name. */
function wordFits(pill: HTMLElement, head: Element): boolean {
  const name = head.querySelector(".brand-name");
  if (name === null) return false;
  const widest = Math.max(contentWidth(name), contentWidth(head.querySelector(".brand-version")));
  const room = pill.getBoundingClientRect().right - name.getBoundingClientRect().left;
  return pillWordFits(room, widest, contentWidth(pill.querySelector(".update-pill-label")));
}

/** `place`: where this one stands; it shows only while that is the place for it. */
export function UpdatePillButton({ place = "notes" }: { place?: UpdatePlace }) {
  return useContext(UpdatePlaceContext) === place ? <Pill place={place} /> : null;
}

function Pill({ place }: { place: UpdatePlace }) {
  const t = useT();
  const view = useUpdate();
  const [busy, setBusy] = useState(false);
  // A second click can come before the first one's state is drawn: the ref holds it at once.
  const calling = useRef(false);
  const button = useRef<HTMLButtonElement>(null);
  const [wordless, setWordless] = useState(false);
  const pill = updatePill(view);
  const shown = pill !== null;

  // Before the paint, and again whenever the sidebar is dragged to another width.
  useLayoutEffect(() => {
    const element = button.current;
    const head = element?.closest(".nav-head");
    if (place !== "sidebar" || !shown || !element || !head) return;
    const measure = () => {
      setWordless(!wordFits(element, head));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(measure);
    watch.observe(head);
    return () => {
      watch.disconnect();
    };
  }, [place, shown, t]);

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
      ref={button}
      className={[
        "update-pill",
        ...(place === "sidebar" ? ["in-head"] : []),
        ...(place === "sidebar" && wordless ? ["wordless"] : []),
        ...(pill.installing ? ["installing"] : []),
      ].join(" ")}
      data-focus-id="update"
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
