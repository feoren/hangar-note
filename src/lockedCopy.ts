// Copying from a page of locked notes outside its editor (ADR 0053): a title, an earlier version,
// a search. Like the editor's text it goes through the backend, which keeps it out of the
// clipboard history; what is typed for the code goes nowhere at all.

/** Puts a text on the clipboard through the backend; `false` when it was refused. */
export type SecretCopy = (text: string) => Promise<boolean>;

/** Marks what never reaches the clipboard from here: the code, whole or in groups. */
const NO_COPY = "[data-no-copy]";

const isField = (target: EventTarget | null): boolean =>
  target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement;

/** The element an event is told at: a dragged selection names a piece of text instead. */
const elementOf = (target: EventTarget | null): Element | null =>
  target instanceof Element ? target : target instanceof Node ? target.parentElement : null;

/** The text selected now, in a field or on the page. */
export function selectedText(target: EventTarget | null): string {
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return target.value.slice(target.selectionStart ?? 0, target.selectionEnd ?? 0);
  }
  return window.getSelection()?.toString() ?? "";
}

/** Whether the selection holds `node` or a part of it, wherever it starts and ends. */
function selectionTouches(node: Node): boolean {
  const selection = window.getSelection();
  if (selection === null || selection.isCollapsed || selection.rangeCount === 0) return false;
  return selection.getRangeAt(0).intersectsNode(node);
}

/** For `onCopy` and `onCut`; the editor has answered its own events already. */
export function copySecret(
  event: { defaultPrevented: boolean; preventDefault: () => void; target: EventTarget | null },
  copy: (text: string) => unknown,
): void {
  if (event.defaultPrevented) return;
  event.preventDefault();
  const { target } = event;
  if (elementOf(target)?.closest(NO_COPY) != null) return;
  // A selection that only runs over the code holds it all the same.
  if (!isField(target) && [...document.querySelectorAll(NO_COPY)].some(selectionTouches)) return;
  const text = selectedText(target);
  if (text !== "") copy(text);
}

/**
 * Takes over copying, cutting and dragging for all that concerns `page`, until the answer is
 * called. The browser tells such an event at the start of the selection, which may lie beside the
 * page (Ctrl+A), so the page's own handlers would never hear of it. `copyNow` is asked each time;
 * `null` leaves the event as it is.
 */
export function guardSecret(page: Element, copyNow: () => SecretCopy | null): () => void {
  const concerns = (target: EventTarget | null): boolean => {
    if (target instanceof Node && page.contains(target)) {
      // The editor answers itself (editorSecret.ts); what it leaves reaches the page's handlers.
      return elementOf(target)?.closest(".cm-editor") == null;
    }
    // A field beside the page gives only its own words.
    return !isField(target) && selectionTouches(page);
  };
  const onCopy = (event: Event) => {
    const copy = concerns(event.target) ? copyNow() : null;
    if (copy !== null) copySecret(event, copy);
  };
  const onDrag = (event: Event) => {
    if (concerns(event.target) && copyNow() !== null) event.preventDefault();
  };
  document.addEventListener("copy", onCopy, true);
  document.addEventListener("cut", onCopy, true);
  document.addEventListener("dragstart", onDrag, true);
  return () => {
    document.removeEventListener("copy", onCopy, true);
    document.removeEventListener("cut", onCopy, true);
    document.removeEventListener("dragstart", onDrag, true);
  };
}

/** The way onto the clipboard while the page of the locked notes shows open ones. */
let offered: (() => SecretCopy | null) | null = null;

/** For what lies beside the page but may hold words said into it; ends with the answer. */
export function offerSecretCopy(copyNow: () => SecretCopy | null): () => void {
  offered = copyNow;
  return () => {
    if (offered === copyNow) offered = null;
  };
}

/** `null` while copying goes the way of every other note. */
export const secretCopy = (): SecretCopy | null => offered?.() ?? null;
