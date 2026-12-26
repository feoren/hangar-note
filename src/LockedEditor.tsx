// The editor of a locked note (ADR 0053), in the notes area and on the desktop: the one of every
// other note without spell check, images and the plain way onto the clipboard. It is made and
// destroyed with the element it stands in, so a cover that takes the element away takes the text
// and its undo history too.

import { useLayoutEffect, useRef, type RefObject } from "react";

import type { CursorStore } from "./cursorStats";
import { editorDue } from "./dueDates";
import { createNoteEditor, type NoteEditor } from "./editor";
import { editorCalc } from "./editorCalc";
import { foldWords } from "./editorFold";
import { formatBarWords } from "./editorFormatBar";
import { useFindKeys } from "./findKeys";
import { useT } from "./i18n";
import type { OutlineStore } from "./outline";
import { currentPlatform, matchNoteShortcut } from "./shortcuts";

const PLATFORM = currentPlatform();

interface Props {
  className: string;
  /** Asked once, when the editor is made. */
  text: () => string;
  readOnly: boolean;
  lineNumbers: boolean;
  onChange: (text: string) => void;
  copy: (text: string) => Promise<boolean>;
  onImageRefused: () => void;
  editorRef: RefObject<NoteEditor | null>;
  /** Where the status line gets the cursor's numbers from; without one nobody measures. */
  cursor?: CursorStore;
  /** The headings for the notes area's outline, and folding; the sticky note has neither. */
  outline?: OutlineStore;
}

export function LockedEditor(props: Props) {
  const { className, readOnly, lineNumbers, editorRef } = props;
  const t = useT();
  const host = useRef<HTMLDivElement>(null);
  const latest = useRef(props);
  useLayoutEffect(() => {
    latest.current = props;
  });

  useLayoutEffect(() => {
    const element = host.current;
    if (element === null) return;
    const made = createNoteEditor(element, {
      secret: { copy: (text) => latest.current.copy(text) },
      text: latest.current.text(),
      label: t("note.editorLabel"),
      placeholder: t("note.placeholder"),
      taskLabel: t("note.task"),
      readOnly: latest.current.readOnly,
      lineNumbers: latest.current.lineNumbers,
      onChange: (text) => {
        latest.current.onChange(text);
      },
      onFocus: () => undefined,
      ...(latest.current.cursor === undefined ? {} : { onCursor: latest.current.cursor.set }),
      codeCopy: {
        label: t("code.copy"),
        copied: t("code.copied"),
        copy: (text) => latest.current.copy(text),
      },
      hiddenChar: (code) => t("code.hiddenChar", { code }),
      due: editorDue(t),
      calc: editorCalc(t),
      formatBar: formatBarWords(t, PLATFORM),
      ...(latest.current.outline === undefined
        ? {}
        : { sections: { words: foldWords(t), store: latest.current.outline } }),
      onImageRefused: () => {
        latest.current.onImageRefused();
      },
    });
    editorRef.current = made;
    return () => {
      made.destroy();
      if (editorRef.current === made) editorRef.current = null;
    };
    // The language of its labels does not make the editor anew.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useLayoutEffect(() => {
    editorRef.current?.setReadOnly(readOnly);
  }, [editorRef, readOnly]);

  useLayoutEffect(() => {
    editorRef.current?.setLineNumbers(lineNumbers);
  }, [editorRef, lineNumbers]);

  useFindKeys(host, editorRef);

  return (
    <div
      className={className}
      ref={host}
      onKeyDownCapture={(event) => {
        const action = matchNoteShortcut(event.nativeEvent, PLATFORM);
        if (action === null || action === "leave" || action === "newNote") return;
        // No links to other notes here: Ctrl+K is left to the command search (ADR 0059).
        if (action === "link") return;
        event.preventDefault();
        event.stopPropagation();
        editorRef.current?.format(action);
      }}
    />
  );
}
