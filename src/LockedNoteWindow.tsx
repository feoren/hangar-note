// A locked note on the desktop (ADR 0053), in its own frameless window. It starts covered: a lock,
// one name that is the same for every locked note, and "Unlock". Its title is nowhere but in its
// own text, not in the window's title either, and its color shows only while it is open.

import {
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";

import { onCloseRequested, openHub, windowReady, type NoteFont } from "./api";
import { noteTone, toneVariables, type Theme } from "./colors";
import type { NoteEditor } from "./editor";
import { useT } from "./i18n";
import { CloseIcon, LockIcon, SearchIcon } from "./icons";
import * as lockedApi from "./lockedApi";
import { copySecret, guardSecret } from "./lockedCopy";
import { LockedEditor } from "./LockedEditor";
import { LockedProblem } from "./LockedNotices";
import { LockedSticky, type StickyView } from "./lockedSticky";
import type { Look } from "./looks";
import { applyNoteTextStyle } from "./noteTextStyle";
import { currentPlatform, findShortcutLabel } from "./shortcuts";
import { useStickyCalm } from "./stickyCalm";
import { UnsavedMark } from "./UnsavedMark";
import { fadeVariables } from "./stickyFade";
import { TEXT_SIZE_DEFAULT } from "./textSize";

const PLATFORM = currentPlatform();

interface Props {
  label: string;
  theme: Theme;
  look: Look;
  font: NoteFont | undefined;
  size: number | undefined;
}

export function LockedNoteWindow({ label, theme, look, font, size = TEXT_SIZE_DEFAULT }: Props) {
  const t = useT();
  const [sticky] = useState(
    () => new LockedSticky(lockedApi, { commit: flushSync, openHub: () => void openHub() }),
  );
  const copyText = useCallback((text: string) => sticky.copy(text), [sticky]);
  const view = useSyncExternalStore(sticky.subscribe, sticky.get);
  const { note } = view;
  const page = useRef<HTMLDivElement>(null);
  const editor = useRef<NoteEditor | null>(null);

  // Ctrl+A may select from beside the note, where its own handlers hear nothing.
  useEffect(
    () => (page.current === null ? undefined : guardSecret(page.current, () => copyText)),
    [copyText],
  );

  useEffect(() => {
    let live = true;
    // The cover comes first: without its listener nothing of the note is asked for.
    const listeners = [
      lockedApi.onLockedCover(label, sticky.cover),
      lockedApi.onLockedChanged(label, () => void sticky.refresh()),
      onCloseRequested(label, () => void sticky.close()),
    ];
    void Promise.all(listeners)
      .then(() => (live ? sticky.start() : undefined))
      .catch(() => null)
      .finally(() => {
        // Covered or not, the window shows itself; without listeners it only offers to unlock.
        if (live) void windowReady().catch(() => null);
      });
    return () => {
      live = false;
      for (const listening of listeners) {
        void listening
          .then((stop) => {
            stop();
          })
          .catch(() => null);
      }
    };
  }, [label, sticky]);

  useEffect(() => {
    void lockedApi
      .lockedSetNames(t("sharedNotes.otherVersion"), t("notes.untitled"))
      .catch(() => null);
  }, [t]);

  useEffect(() => {
    applyNoteTextStyle(document, font, size);
  }, [font, size]);

  const { calm, unsaved } = useStickyCalm({
    busy: false,
    saving: note !== null && (view.save === "pending" || view.save === "saving"),
  });

  const copy = (event: React.ClipboardEvent) => {
    copySecret(event, copyText);
  };
  return (
    <div
      ref={page}
      className={["note shared-sticky locked-sticky", note === null && "covered", calm && "calm"]
        .filter(Boolean)
        .join(" ")}
      data-look={look}
      // Covered every locked note looks alike.
      style={{ ...toneVariables(noteTone(note?.color ?? "slate", theme)), ...fadeVariables() }}
      onCopy={copy}
      onCut={copy}
      onDragStart={(event) => {
        event.preventDefault();
      }}
      onKeyDownCapture={sticky.input}
      onPointerDownCapture={sticky.input}
      onWheelCapture={sticky.input}
    >
      <header className="note-head" data-tauri-drag-region title={t("note.drag")}>
        <span className="note-head-fill" data-tauri-drag-region />
        {unsaved && <UnsavedMark />}
        {/* No menu here, so the search has a button of its own. */}
        {note !== null && (
          <button
            type="button"
            className="icon-button"
            title={t("common.withShortcut", {
              label: t("find.menu"),
              keys: findShortcutLabel("find", PLATFORM, t),
            })}
            aria-label={t("find.menu")}
            onClick={() => {
              editor.current?.find("find");
            }}
          >
            <SearchIcon />
          </button>
        )}
        {note !== null && (
          <button
            type="button"
            // Stays in sight at rest: it also says that this note is a locked one, open now.
            className="icon-button stays"
            title={t("locked.lockNow")}
            aria-label={t("locked.lockNow")}
            onClick={() => {
              sticky.lockNow();
            }}
          >
            <LockIcon />
          </button>
        )}
        <button
          type="button"
          className="icon-button"
          title={t("note.close")}
          aria-label={t("note.close")}
          onClick={() => void sticky.close()}
        >
          <CloseIcon />
        </button>
      </header>
      {/* Stays through every cover, so that a screen reader hears of it. */}
      <p className="sr-only" role="status">
        {note === null && view.status !== null ? t("locked.closed") : ""}
      </p>
      {note === null ? (
        <Cover key={view.epoch} sticky={sticky} view={view} />
      ) : (
        <Open
          key={`${String(view.epoch)}-${String(view.key)}`}
          sticky={sticky}
          view={view}
          editor={editor}
        />
      )}
    </div>
  );
}

function Cover({ sticky, view }: { sticky: LockedSticky; view: StickyView }) {
  const t = useT();
  const { status, busy, problem } = view;
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    // Where the focus was in the text that is gone; no other window is disturbed by it.
    if (document.hasFocus()) button.current?.focus();
  }, []);
  // Open, and yet this note did not come: it is gone or cannot be read.
  const unreadable = status !== null && status.session !== null && !status.otherVault;
  return (
    <div className="locked-cover">
      <LockIcon size={28} />
      <p className="locked-cover-name">{t("locked.sticky")}</p>
      {busy ? (
        <>
          <p className="locked-cover-line">{t("locked.helloHint")}</p>
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              sticky.cancelPrompt();
            }}
          >
            {t("sharedNotes.cancel")}
          </button>
        </>
      ) : status?.otherVault === true ? (
        <p className="locked-cover-line">{t("locked.stickyOther")}</p>
      ) : unreadable && problem !== null ? (
        <button type="button" className="secondary-button" onClick={() => void sticky.close()}>
          {t("locked.stickyLeave")}
        </button>
      ) : (
        <button
          ref={button}
          type="button"
          className="primary-button"
          disabled={status === null || unreadable}
          onClick={() => void sticky.unlock()}
        >
          {t("sharedNotes.unlockButton")}
        </button>
      )}
      {status?.charactersMissing === true && problem !== "late" && (
        <p className="locked-cover-line">{t("locked.charactersMissing")}</p>
      )}
      <LockedProblem code={problem} otherwise={unreadable ? "locked.errDamaged" : "error.failed"} />
    </div>
  );
}

interface OpenProps {
  sticky: LockedSticky;
  view: StickyView;
  editor: RefObject<NoteEditor | null>;
}

function Open({ sticky, view, editor }: OpenProps) {
  const t = useT();
  const { note, save, problem, told } = view;
  useEffect(() => {
    if (document.hasFocus()) editor.current?.focus();
  }, [editor]);
  if (note === null) return null;
  return (
    <>
      <div className="note-body">
        <LockedEditor
          className="note-editor"
          text={sticky.text}
          readOnly={view.closing || note.freshness !== "current"}
          lineNumbers={false}
          editorRef={editor}
          onChange={sticky.change}
          copy={(text) => sticky.copy(text)}
          onImageRefused={() => {
            sticky.imagesRefused();
          }}
        />
      </div>
      {note.freshness !== "current" && (
        <p className="note-message" role="status">
          {t(note.freshness === "older" ? "locked.older" : "locked.conflict")}
        </p>
      )}
      {save === "failed" ? (
        <p className="note-message note-error" role="alert">
          {t("locked.saveFailed")}
        </p>
      ) : (
        problem !== null && (
          <div className="note-message note-error">
            <LockedProblem code={problem} />
          </div>
        )
      )}
      {told !== null && (
        <p className="note-message" role="status">
          {t(
            told === "copied"
              ? "locked.copied"
              : told === "savedAsCopy"
                ? "locked.savedAsCopy"
                : "locked.noImages",
          )}
        </p>
      )}
    </>
  );
}
