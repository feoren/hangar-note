// What the parts of an open note (NoteParts.tsx) show and do for the note of one pane (ADR 0071).
// The layouts hand the notes area's whole model to those parts; for a pane beside others the same
// model comes with these fields of that pane instead (NotePanes.tsx).

import {
  showNoteAlways,
  toDesktop,
  type HangarWaiting,
  type HiddenSticky,
  type NoteFolder,
} from "./api";
import { copyText } from "./clipboard";
import type { NoteColor } from "./colors";
import { isWaiting } from "./hangarSend";
import type { Translate } from "./i18n";
import { backlinkPlaces } from "./links";
import type { FileScope } from "./noteFiles";
import type { ImageScope } from "./noteImages";
import type { NoteRef } from "./notes";
import type { Notice } from "./NoticeSlot";
import { hiddenSticky, isHiddenSticky } from "./projectSticky";
import type { NotePane } from "./useNotePane";

interface FieldsEnv {
  t: Translate;
  writable: boolean;
  /** Whether the chat has a Hangar to ask (ADR 0050). */
  chatInstalled: boolean;
  /** The focused pane's index. */
  focused: number;
  waiting: readonly HangarWaiting[];
  hiddenStickies: readonly HiddenSticky[];
  keyOfFolder: (folder: NoteFolder) => string | null;
  imagesOf: (folder: NoteFolder) => ImageScope;
  filesOf: (folder: NoteFolder) => FileScope;
  projectLabel: (folder: NoteFolder) => string;
  inform: (notice: Notice) => void;
  report: (notice: Notice) => void;
  fail: (error: unknown) => void;
  putOnDesktop: (place: typeof toDesktop, pane: NotePane) => Promise<void>;
  backFromDesktop: (pane: NotePane) => Promise<void>;
  pickColor: (ref: NoteRef, color: NoteColor) => void;
  pickSymbol: (ref: NoteRef, symbol: string | null) => void;
}

/** Named as a hook because what it answers acts on the panes' refs, always from an event. */
export function usePaneFields(env: FieldsEnv) {
  const { t, writable, fail, inform, report, keyOfFolder, hiddenStickies } = env;
  return (pane: NotePane) => {
    const { note, preview, taskBoard } = pane;
    /** The note while it is edited here (not on the desktop): its save state and preview. */
    const openText = note !== null && !note.onDesktop ? note : null;
    /** The note's scope key, `null` before the folders are known. */
    const scopeKey = note === null ? null : (note.folderKey ?? keyOfFolder(note.folder));
    const hidden = note?.onDesktop === true && isHiddenSticky(hiddenStickies, scopeKey, note.id);
    const setChat = (open: boolean) => {
      if (open && preview) pane.showAs("text");
      pane.setChatOpen(open);
    };
    return {
      paneIndex: pane.index,
      note,
      stats: pane.stats,
      shownTitle: pane.shownTitle,
      titleShown: pane.titleShown,
      renaming: pane.renaming,
      setRenaming: pane.setRenaming,
      commitRename: pane.commitRename,
      /** The editor is out of sight, behind the preview or the task board. */
      preview,
      previewShown: pane.previewShown,
      /** What the task board needs (ADR 0077), `null` while it is not shown. */
      taskBoard: taskBoard === null ? null : { ...taskBoard, active: pane.index === env.focused },
      toggleBoard: pane.toggleBoard,
      previewHtml: pane.previewHtml,
      /** The note's images and their words, for the preview's image slots (ADR 0038). */
      previewImages: note === null ? null : env.imagesOf(note.folder),
      /** Its attached files, for the preview's cards (ADR 0065). */
      previewFiles: note === null ? null : env.filesOf(note.folder),
      onPreviewClick: pane.onPreviewClick,
      onPreviewKeyDown: pane.onPreviewKeyDown,
      togglePreview: pane.togglePreview,
      attachEditorHost: pane.attachEditorHost,
      shownCount: pane.shownCount,
      cursor: pane.cursor,
      held: pane.held,
      copyOpenText: async () => {
        // The text to the clipboard (a held draft), so it survives.
        if (await copyText(pane.textRef.current)) inform({ message: t("notes.copied") });
        else report({ message: t("notes.copyFailed") });
      },
      unsaved: pane.unsaved,
      dirty: pane.dirty,
      openText,
      openWaiting: note?.id != null && isWaiting(env.waiting, scopeKey, note.id),
      openHidden: hidden,
      /** The program that hides its sticky note (ADR 0052), if one does. */
      openHiddenBy: hidden
        ? (hiddenSticky(hiddenStickies, scopeKey, note.id)?.program ?? null)
        : null,
      showAlways: () => {
        if (note?.id != null) void showNoteAlways(note.folder, note.id).catch(fail);
      },
      putOnDesktop: (place = toDesktop) => env.putOnDesktop(place, pane),
      bringToFront: () => {
        const open = pane.noteRef.current;
        if (open?.id != null) void toDesktop(open.folder, open.id).catch(fail);
      },
      backFromDesktop: () => env.backFromDesktop(pane),
      pickOpenColor: (color: NoteColor) => {
        const open = pane.noteRef.current;
        if (open?.id != null) env.pickColor({ folder: open.folder, id: open.id }, color);
      },
      pickOpenSymbol: (symbol: string | null) => {
        const open = pane.noteRef.current;
        if (open?.id != null) env.pickSymbol({ folder: open.folder, id: open.id }, symbol);
      },
      // A note from another project or level names it, so two notes of one title stay apart.
      backlinks: backlinkPlaces(
        pane.backlinks,
        { key: scopeKey, path: note?.folder.path ?? null },
        (path) => env.projectLabel({ path }),
      ),
      // The chat at the foot of the note (ADR 0050); the preview has no editor to write into.
      chat: {
        offered: env.chatInstalled && writable && openText !== null && openText.id !== null,
        open: pane.chatOpen,
        // The preview has no editor to write into: the chat waits out of sight.
        hidden: preview,
        /** Its keys belong to the focused note. */
        keys: pane.index === env.focused,
        setOpen: setChat,
        toggle: () => {
          setChat(!(pane.chatOpen && !preview));
        },
        host: {
          editor: () => pane.editor.current,
          flush: pane.flush,
          note: () => {
            const open = pane.noteRef.current;
            return open?.id == null ? null : { folder: open.folder, id: open.id };
          },
        },
      },
    };
  };
}

export type PaneFields = ReturnType<ReturnType<typeof usePaneFields>>;
