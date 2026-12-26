// What the page tests need to work a component by hand, without a testing library.

import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";

Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });

let root: Root | null = null;
let host: HTMLElement | null = null;

export async function settle(): Promise<void> {
  await act(async () => {
    for (let i = 0; i < 10; i++) await Promise.resolve();
  });
}

export async function mount(node: ReactNode): Promise<HTMLElement> {
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  act(() => {
    root?.render(node);
  });
  await settle();
  return host;
}

export function update(node: ReactNode): void {
  act(() => {
    root?.render(node);
  });
}

export function unmount(): void {
  act(() => {
    root?.unmount();
  });
  host?.remove();
  root = null;
  host = null;
}

/** The button with this accessible name (its label or its text), if there is one. */
export function findButton(name: string): HTMLButtonElement | null {
  return (
    Array.from(document.querySelectorAll("button")).find(
      (button) => (button.getAttribute("aria-label") ?? button.textContent).trim() === name,
    ) ?? null
  );
}

export async function press(element: HTMLElement | string): Promise<void> {
  const target = typeof element === "string" ? findButton(element) : element;
  if (target === null) throw new Error(`no button ${typeof element === "string" ? element : ""}`);
  act(() => {
    target.click();
  });
  await settle();
}

/** Sets a field's value the way typing does. */
export function type(field: HTMLInputElement | HTMLTextAreaElement, value: string): void {
  act(() => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value")?.set?.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
