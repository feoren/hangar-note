// What the WebView does on its own but an app must not: its default context menu ("Reload",
// "Print", "Inspect") outside text fields, and in release builds the keys that reload, print or
// search the page (shortcuts.ts). Text fields and the note editor keep their context menu with
// cut, copy, paste and the spelling suggestions.
//
// Tauri 2.12 cannot turn WebView2's browser keys off from Rust: wry has
// `with_browser_accelerator_keys`, but tauri-runtime-wry never calls it. Doing it by hand through
// `with_webview` would mean unsafe COM calls, two new dependencies and Windows only, while this
// works the same on every platform.
//
// And files dragged onto a window: without Tauri's drop handler (windows.rs, which would give their
// paths to every window) the WebView would open them and the editor read them in. They are refused,
// except over a note whose editor takes them itself (ADR 0065); either way the page never goes
// anywhere.

import { currentPlatform, isBrowserKey, type Platform } from "./shortcuts";

/** Input fields and the note editor (contenteditable) keep their context menu. */
export function editable(target: EventTarget | null): boolean {
  return (
    target instanceof Element &&
    target.closest('input, textarea, [contenteditable]:not([contenteditable="false"])') !== null
  );
}

/** The mark of an editor that handles dropped files itself (editorFiles.ts, editorImages.ts). */
export const FILE_DROP = "data-file-drop";
/** A read only note takes none: its editor says so with `aria-readonly`. */
const DROP_TARGET = `.cm-content[${FILE_DROP}]:not([aria-readonly="true"])`;

function takesFiles(target: EventTarget | null): boolean {
  const element = target instanceof Element ? target : null;
  const node = element ?? (target instanceof Node ? target.parentElement : null);
  return node?.closest(DROP_TARGET) != null;
}

export interface GuardOptions {
  /** Catch reloading and printing; off in development, where reloading helps. */
  blockBrowserKeys: boolean;
  platform?: Platform;
}

/** Installs the guard on `target`; the returned function removes it again. */
export function installBrowserGuard(target: Window, options: GuardOptions): () => void {
  const platform = options.platform ?? currentPlatform();
  const onContextMenu = (event: MouseEvent) => {
    if (!editable(event.target)) event.preventDefault();
  };
  // Capture phase: before the editor or any element can stop the key on its way.
  const onKey = (event: KeyboardEvent) => {
    if (options.blockBrowserKeys && isBrowserKey(event, platform)) event.preventDefault();
  };
  // Capture phase and no further: nothing else must read the file. Text being dragged passes.
  const onFileDrag = (event: DragEvent) => {
    const data = event.dataTransfer;
    if (!data?.types.includes("Files") || takesFiles(event.target)) return;
    event.preventDefault();
    event.stopPropagation();
    data.dropEffect = "none";
  };
  // After the editor, which ignores an event that is already prevented: what it let pass is
  // accepted as a copy, and the WebView never opens the file.
  const onTakenDrag = (event: DragEvent) => {
    const data = event.dataTransfer;
    if (!data?.types.includes("Files") || !takesFiles(event.target)) return;
    event.preventDefault();
    data.dropEffect = "copy";
  };
  const fileDrags = ["dragenter", "dragover", "drop"] as const;
  for (const type of fileDrags) {
    target.addEventListener(type, onFileDrag, true);
    target.addEventListener(type, onTakenDrag);
  }
  target.addEventListener("contextmenu", onContextMenu);
  target.addEventListener("keydown", onKey, true);
  return () => {
    for (const type of fileDrags) {
      target.removeEventListener(type, onFileDrag, true);
      target.removeEventListener(type, onTakenDrag);
    }
    target.removeEventListener("contextmenu", onContextMenu);
    target.removeEventListener("keydown", onKey, true);
  };
}
