// Keeps Tab inside the paper look's open sheet (PaperLayout.tsx, LockedOpen.tsx), a modal dialog.

/** What can take the focus inside the sheet. */
const FOCUSABLE =
  'button:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex="-1"]), [contenteditable="true"]';

type SheetKey = Pick<
  React.KeyboardEvent<HTMLElement>,
  "key" | "shiftKey" | "defaultPrevented" | "currentTarget" | "preventDefault"
>;

/** For the sheet's `onKeyDown`: Tab at one end goes on at the other. */
export function keepTabIn(event: SheetKey): void {
  // The editor indents a list with it.
  if (event.key !== "Tab" || event.defaultPrevented) return;
  const items = Array.from(event.currentTarget.querySelectorAll<HTMLElement>(FOCUSABLE)).filter(
    // Buttons Tab leaves out, such as the editor's format bar, are no end to go on from. Asked by
    // the attribute: Chromium says `tabIndex` -1 for the editor's text too, which Tab does reach.
    (element) => element.getAttribute("tabindex") !== "-1" && !element.closest("[hidden]"),
  );
  const first = items[0];
  const last = items[items.length - 1];
  if (first === undefined || last === undefined) return;
  if (event.shiftKey && document.activeElement === first) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault();
    first.focus();
  }
}
