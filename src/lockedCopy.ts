// Copying from a page of locked notes outside its editor (ADR 0053): a title, an earlier version,
// a search. Like the editor's text it goes through the backend, which keeps it out of the
// clipboard history; what is typed for the code goes nowhere at all.

/** The text selected now, in a field or on the page. */
export function selectedText(target: EventTarget | null): string {
  if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
    return target.value.slice(target.selectionStart ?? 0, target.selectionEnd ?? 0);
  }
  return window.getSelection()?.toString() ?? "";
}

/** For `onCopy` and `onCut`; the editor has answered its own events already. */
export function copySecret(
  event: { defaultPrevented: boolean; preventDefault: () => void; target: EventTarget | null },
  copy: (text: string) => unknown,
): void {
  if (event.defaultPrevented) return;
  event.preventDefault();
  const { target } = event;
  // Marks what never reaches the clipboard from here: the code, whole or in groups.
  if (target instanceof Element && target.closest("[data-no-copy]") !== null) return;
  const text = selectedText(target);
  if (text !== "") copy(text);
}
