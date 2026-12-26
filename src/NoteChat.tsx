// The chat at the foot of an open note (ADR 0050): the question, the model, and what became of the
// answer. The proposal itself stands in the note (editorChat.ts). The course of a chat lives in
// chatController.ts; this file only draws it. It stays mounted while its note is open, so the
// history lasts that long, and renders nothing while the panel is closed. A proposal that waits
// keeps the panel there: nothing but "Keep" or "Discard" decides about it. So does a run or a
// question while the note stops offering the chat: what waits never vanishes without a word.

import {
  useId,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import { chatBackend } from "./chatApi";
import {
  createChatController,
  LONG_NOTE_CHARS,
  type ChatHost,
  type ChatState,
} from "./chatController";
import { ModelButton, WaitingProviders } from "./ChatModelPicker";
import { effortFor, elapsedText, withIdea } from "./chatModels";
import { allowed, lostText, unavailableText } from "./chatRules";
import { visible } from "./hiddenChars";
import { useT, type MessageKey } from "./i18n";
import { AlertIcon, CheckIcon, CloseIcon, SendIcon, SparkleIcon, StopIcon } from "./icons";
import { Named } from "./Named";
import {
  chatShortcutLabel,
  currentPlatform,
  endsComposition,
  matchChatShortcut,
} from "./shortcuts";

const PLATFORM = currentPlatform();

export function ChatButton({ open, onToggle }: { open: boolean; onToggle: () => void }) {
  const t = useT();
  const label = t("common.withShortcut", {
    label: t("chat.title"),
    keys: chatShortcutLabel(PLATFORM, t),
  });
  return (
    <button
      type="button"
      className={open ? "icon-button toggle on" : "icon-button toggle"}
      aria-pressed={open}
      aria-label={t("chat.title")}
      title={label}
      onClick={onToggle}
    >
      <SparkleIcon />
    </button>
  );
}

/** Ready questions for a new chat: the words on the button and the question itself. */
const IDEAS: readonly { name: MessageKey; text: MessageKey }[] = [
  { name: "chat.ideaSummary", text: "chat.ideaSummaryText" },
  { name: "chat.ideaTasks", text: "chat.ideaTasksText" },
  { name: "chat.ideaSpelling", text: "chat.ideaSpellingText" },
  { name: "chat.ideaShorter", text: "chat.ideaShorterText" },
];

/** After this long without a word the wait is explained. */
const LONG_THINKING_MS = 30_000;

/** That the AI is at work and for how long; a screen reader hears the turns of a run instead. */
function Working({ thinking }: { thinking: boolean }) {
  const t = useT();
  const [passed, setPassed] = useState(0);
  useEffect(() => {
    const start = Date.now();
    const timer = setInterval(() => {
      setPassed(Date.now() - start);
    }, 1_000);
    return () => {
      clearInterval(timer);
    };
  }, []);
  const time = elapsedText(passed);
  return (
    <div className="chat-working" aria-hidden="true">
      <p>
        <span className="chat-dots">
          <span />
          <span />
          <span />
        </span>
        {t(thinking ? "chat.thinking" : "chat.writing")}
        {time !== null && <span className="chat-time">{time}</span>}
      </p>
      {thinking && passed >= LONG_THINKING_MS && (
        <p className="chat-status">{t("chat.thinkingLong")}</p>
      )}
    </div>
  );
}

/** The links a proposal adds, to be read before it is kept. */
function newLinks(t: ReturnType<typeof useT>, state: ChatState): string[] {
  if (state.phase.kind !== "proposal") return [];
  const { lost } = state.phase;
  const lines: string[] = [];
  if (lost.added.length > 0) {
    const links = t("chat.newLinks", { links: lost.added.map(visible).join(", ") });
    const more = lost.more > 0 ? t("chat.moreLinks", { count: lost.more }) : null;
    lines.push(more === null ? links : `${links} ${more}`);
  }
  return lines;
}

/** What a screen reader hears: the turns of a run, never the streaming text. */
function announcement(t: ReturnType<typeof useT>, state: ChatState): string {
  if (state.problem) return t(state.problem.key, state.problem.params);
  const last = state.entries.at(-1);
  switch (state.phase.kind) {
    case "writing":
      return t("chat.writing");
    case "proposal":
      return [
        t("chat.ready"),
        lostText(t, state.phase.lost),
        t("chat.changes", { count: state.phase.places }),
        ...newLinks(t, state),
        visible(last?.reply ?? ""),
      ]
        .filter(Boolean)
        .join(" ");
    case "idle": {
      if (!last) return "";
      const status = last.status === null ? null : t(last.status);
      const cut = last.cut ? t("chat.incomplete") : null;
      return [visible(last.reply), status, cut].filter(Boolean).join(" ");
    }
    default:
      return "";
  }
}

/** Takes the focus only where it can: a small sticky note leaves out the question for a while. */
function focusOn(target: HTMLElement | null): boolean {
  if (target === null || target.getClientRects().length === 0) return false;
  target.focus();
  return true;
}

/** A dialog that is not around the note holds the keys. */
function behindDialog(anchor: Element | null): boolean {
  const dialogs = document.querySelectorAll(
    'dialog[open], [aria-modal="true"], [role="alertdialog"]',
  );
  return Array.from(dialogs).some(
    (dialog) => !dialog.contains(anchor) && dialog.closest(".note-chat") === null,
  );
}

export interface NoteChatProps {
  host: ChatHost;
  /** A shared note: models on this computer only. */
  shared: boolean;
  /** The note can be asked about now: Hangar is there and the note can be written. */
  offered: boolean;
  open: boolean;
  /** Whether its keys are meant for it: of several notes side by side only the focused one. */
  keys?: boolean;
  onOpenChange: (open: boolean) => void;
  /** The note cannot show it now (rolled up, preview): the chat stays as it is, unseen. */
  hidden?: boolean | undefined;
}

export function NoteChat(props: NoteChatProps) {
  const { host, shared, offered, open, onOpenChange, hidden = false, keys = true } = props;
  const consentText = useId();
  const t = useT();
  const [controller] = useState(() => createChatController(host, chatBackend, { shared }));
  // The windows build the host anew while drawing; its functions read their refs when called.
  useEffect(() => {
    controller.attach(host);
    controller.describe({ removed: t("chat.oldLine"), added: t("chat.newLine") });
  });
  const state = useSyncExternalStore(controller.subscribe, controller.get);
  const [question, setQuestion] = useState("");
  const [note, setNote] = useState({ length: 0, selected: false });
  const anchor = useRef<HTMLSpanElement>(null);
  const section = useRef<HTMLElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const consent = useRef<HTMLDivElement>(null);
  const decision = useRef<HTMLDivElement>(null);
  const without = useRef<HTMLDivElement>(null);
  const log = useRef<HTMLDivElement>(null);
  const { phase, entries, models, problem } = state;
  const busy = phase.kind === "starting" || phase.kind === "writing";
  // Opened and no longer offered, the panel stays for what it holds, until it is closed.
  const holds = phase.kind !== "idle" || entries.length > 0 || problem !== null;
  const shown = state.undecided || (open && (offered || holds));

  // Before the panel is watched, so one that opens out of sight reads nothing yet.
  useEffect(() => {
    const tell = () => {
      controller.rest(hidden || document.hidden);
    };
    tell();
    document.addEventListener("visibilitychange", tell);
    return () => {
      document.removeEventListener("visibilitychange", tell);
    };
  }, [controller, hidden]);

  useEffect(() => {
    if (!shown) return;
    controller.watch();
    // Typing changes the length with every key; only what is said from it draws anew.
    const unwatch = controller.watchNote((next) => {
      setNote((old) =>
        old.selected === next.selected &&
        old.length > LONG_NOTE_CHARS === next.length > LONG_NOTE_CHARS
          ? old
          : next,
      );
    });
    return () => {
      unwatch();
      controller.close();
    };
  }, [shown, controller]);

  const leaveRef = useRef(() => {});
  const reachable = offered || shown;
  useEffect(() => {
    if (!reachable || !keys) return;
    const onKey = (event: KeyboardEvent) => {
      if (!matchChatShortcut(event, PLATFORM) || behindDialog(anchor.current)) return;
      event.preventDefault();
      event.stopPropagation();
      if (hidden || !open) onOpenChange(true);
      else leaveRef.current();
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [reachable, keys, open, hidden, onOpenChange]);

  // The focus follows the person, never the run: the question after opening, and again after a
  // step of the chat only when the focus was in the chat already. It never lands on
  // "Keep" or "Start Hangar": the next key of someone typing would press it.
  const toQuestion = useCallback(() => {
    if (!focusOn(input.current) && !focusOn(decision.current)) focusOn(consent.current);
  }, []);
  // Closing gives it back to what had it before, else to the text (`leave`).
  const before = useRef<HTMLElement | null>(null);
  const leaving = useRef(false);
  useEffect(() => {
    if (!open || hidden) return;
    const active = document.activeElement;
    if (section.current?.contains(active) !== true) {
      before.current = active instanceof HTMLElement && active !== document.body ? active : null;
    }
    toQuestion();
  }, [open, hidden, toQuestion]);
  // Noted before the panel is drawn anew: what goes with a step takes the focus with it.
  const inside = useRef(false);
  /** Closes the panel; noted now, as the focus is lost with the panel. */
  const leave = () => {
    leaving.current = section.current?.contains(document.activeElement) === true;
    onOpenChange(false);
  };
  useEffect(() => {
    leaveRef.current = leave;
  });
  // Also once a proposal is decided that kept a closed panel in sight (`inside`).
  useLayoutEffect(() => {
    if (shown) return;
    const left = leaving.current || inside.current;
    leaving.current = false;
    inside.current = false;
    const active = document.activeElement;
    if (!left || (active !== null && active !== document.body)) return;
    if (before.current?.isConnected === true && focusOn(before.current)) return;
    host.editor()?.focus();
  }, [shown, host]);
  useEffect(
    () =>
      controller.subscribe(() => {
        inside.current = section.current?.contains(document.activeElement) === true;
      }),
    [controller],
  );
  const missing = models?.status === "unavailable" ? models.reason : null;
  const wasBusy = useRef(false);
  // After the panel is drawn: only now the question to agree to is gone and the field is back.
  useLayoutEffect(() => {
    const ended = wasBusy.current && !busy;
    wasBusy.current = busy;
    if (phase.kind === "consent") {
      consent.current?.focus();
      return;
    }
    const active = document.activeElement;
    const kept = active !== null && active !== document.body && active.getClientRects().length > 0;
    if (!inside.current || (kept && !ended)) return;
    if (missing === null || busy) toQuestion();
    else focusOn(without.current);
  }, [phase.kind, busy, missing, toQuestion]);

  // The latest turn is in sight, in a small window the whole middle scrolls; there a proposal
  // shows from the top, where what it loses is said.
  useEffect(() => {
    const element = log.current;
    if (!element) return;
    element.scrollTop = element.scrollHeight;
    const middle = element.parentElement;
    if (middle) middle.scrollTop = phase.kind === "proposal" ? 0 : middle.scrollHeight;
  }, [entries, phase.kind]);

  const submit = useCallback(() => {
    void controller.send(question).then((sent) => {
      if (sent) setQuestion("");
    });
  }, [controller, question]);

  if (!shown) return <span ref={anchor} hidden />;

  const usable = models?.status === "ok" ? models : null;
  const needsHangar = missing === "unreachable" || missing === "notInstalled";
  const lost = phase.kind === "proposal" ? lostText(t, phase.lost) : null;
  const current = usable?.models.find((model) => model.id === state.modelId);
  const effort = current ? effortFor(current, state.efforts, usable?.efforts ?? {}) : null;
  const none = usable?.models.some((model) => allowed(model, shared)) === false;
  const fresh = entries.length === 0 && phase.kind === "idle" && usable !== null && !none;
  // Said before the question goes and until the proposal is decided.
  const unchecked =
    busy || phase.kind === "proposal"
      ? state.unchecked
      : current?.lengthChecked === false && note.length > LONG_NOTE_CHARS;
  // The sentence under "Start Hangar" says it already.
  const said = missing !== null && problem?.key === unavailableText(missing);

  return (
    <>
      <span ref={anchor} hidden />
      <section
        ref={section}
        className="note-chat"
        hidden={hidden}
        aria-label={t("chat.title")}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || event.defaultPrevented) return;
          if (endsComposition(event.nativeEvent)) return;
          event.preventDefault();
          event.stopPropagation();
          // One step each: the run, then the panel. A proposal is not thrown away by a key.
          if (busy) controller.stop();
          else if (phase.kind === "consent") controller.decline();
          else if (phase.kind !== "proposal") leave();
        }}
      >
        <p className="sr-only" role="status">
          {announcement(t, state)}
        </p>
        <div className="chat-head">
          <SparkleIcon size={14} />
          <h2>{t("chat.title")}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("chat.close")}
            title={t("chat.close")}
            onClick={leave}
          >
            <CloseIcon />
          </button>
        </div>
        <div className={phase.kind === "proposal" ? "chat-body deciding" : "chat-body"}>
          {fresh && (
            <div className="chat-hello">
              <p>
                {t("chat.hello")}{" "}
                <span>{t(state.modelId === null ? "chat.helloChoose" : "chat.helloSafe")}</span>
              </p>
              <div className="chat-ideas" role="group" aria-label={t("chat.ideas")}>
                {IDEAS.map(({ name, text }) => (
                  <button
                    key={name}
                    type="button"
                    className="chat-idea"
                    title={t(text)}
                    onClick={() => {
                      // Filled in, not sent: the person sees what goes out and can change it.
                      setQuestion(
                        withIdea(
                          question,
                          t(text),
                          IDEAS.map((each) => t(each.text)),
                        ),
                      );
                      input.current?.focus();
                    }}
                  >
                    {t(name)}
                  </button>
                ))}
              </div>
            </div>
          )}
          {entries.length > 0 && (
            <div className="chat-log" ref={log}>
              {entries.map((entry) => (
                <div key={entry.mark} className="chat-turn">
                  <p className="chat-question">{entry.question}</p>
                  {entry.reply !== "" && <p className="chat-reply">{visible(entry.reply)}</p>}
                  {entry.status !== null && <p className="chat-status">{t(entry.status)}</p>}
                  {entry.cut && <p className="chat-problem">{t("chat.incomplete")}</p>}
                  {entry.outcome !== null && (
                    <p className="chat-status chat-outcome">
                      {entry.outcome === "kept" && <CheckIcon size={12} />}
                      {t(entry.outcome === "kept" ? "chat.kept" : "chat.discarded")}
                    </p>
                  )}
                </div>
              ))}
            </div>
          )}
          {busy && <Working thinking={phase.kind === "writing" && phase.thinking} />}
          {unchecked && <p className="chat-problem">{t("chat.lengthUnchecked")}</p>}
          {problem && !said && <p className="chat-problem">{t(problem.key, problem.params)}</p>}
          {missing !== null && (
            <div
              className="chat-box"
              ref={without}
              tabIndex={-1}
              role="group"
              aria-label={t(unavailableText(missing))}
            >
              <p>{t(unavailableText(missing))}</p>
              {needsHangar && (
                <button
                  type="button"
                  className="primary-button"
                  onClick={() => {
                    void controller.startHangar();
                  }}
                >
                  {t("chat.startHangar")}
                </button>
              )}
            </div>
          )}
          {none && (
            <div className="chat-box">
              <p>{t(shared && usable.models.length > 0 ? "chat.teamOnly" : "chat.noModels")}</p>
              <WaitingProviders offered={usable} shared={shared} />
            </div>
          )}
          {lost !== null && (
            <p className="chat-problem chat-lost">
              <AlertIcon size={14} />
              <span>{lost}</span>
            </p>
          )}
          {newLinks(t, state).map((line) => (
            <p key={line} className="chat-status">
              {line}
            </p>
          ))}
        </div>
        {phase.kind === "consent" && (
          <div
            ref={consent}
            className="chat-box chat-consent"
            role="alertdialog"
            tabIndex={-1}
            aria-label={t("chat.consentTitle")}
            aria-describedby={consentText}
          >
            <p id={consentText}>
              <Named
                text={phase.network ? "chat.consentNetwork" : "chat.consentCloud"}
                name={phase.source}
              />{" "}
              {t("chat.consentLasts")}
              {phase.history !== null &&
                ` ${t(phase.history ? "chat.consentHistoryAlong" : "chat.consentHistoryStays")}`}
            </p>
            <div className="chat-actions">
              <button
                type="button"
                className="secondary-button"
                disabled={state.agreeing}
                onClick={controller.decline}
              >
                {t("chat.cancel")}
              </button>
              <button
                type="button"
                className="primary-button"
                disabled={state.agreeing}
                onClick={() => {
                  // Both buttons lock meanwhile; Escape still declines from here.
                  consent.current?.focus();
                  void controller.agree().then((sent) => {
                    if (sent) setQuestion("");
                  });
                }}
              >
                {t("chat.consentYes")}
              </button>
            </div>
          </div>
        )}
        {!open && (
          <p className="chat-problem" role="alert">
            {t("chat.decideFirst")}
          </p>
        )}
        {phase.kind === "proposal" && (
          <div
            ref={decision}
            className="chat-decide"
            role="group"
            tabIndex={-1}
            aria-label={t("chat.ready")}
          >
            <p>
              <strong>{t("chat.ready")}</strong>{" "}
              <span>{t("chat.changes", { count: phase.places })}</span>
            </p>
            <div className="chat-actions">
              <button
                type="button"
                className="primary-button"
                onClick={() => {
                  controller.keep();
                  input.current?.focus();
                }}
              >
                {t("chat.keep")}
              </button>
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  controller.discard();
                  input.current?.focus();
                }}
              >
                {t("chat.discard")}
              </button>
            </div>
          </div>
        )}
        {(missing === null || busy) && (
          <div className="chat-card">
            {note.selected && !busy && phase.kind !== "proposal" && usable !== null && (
              <p className="chat-selection">
                {t("chat.selectionOnly")}{" "}
                <button type="button" className="chat-link" onClick={controller.unselect}>
                  {t("chat.selectionClear")}
                </button>
              </p>
            )}
            {missing === null && (
              <textarea
                ref={input}
                className="chat-input"
                rows={1}
                maxLength={4000}
                value={question}
                readOnly={busy}
                aria-label={t("chat.question")}
                placeholder={t(
                  busy
                    ? "chat.lockedPlaceholder"
                    : phase.kind === "proposal"
                      ? "chat.againPlaceholder"
                      : "chat.placeholder",
                )}
                onChange={(event) => {
                  setQuestion(event.target.value);
                }}
                onKeyDown={(event) => {
                  if (
                    event.key !== "Enter" ||
                    event.shiftKey ||
                    endsComposition(event.nativeEvent)
                  ) {
                    return;
                  }
                  event.preventDefault();
                  submit();
                }}
              />
            )}
            <div className="chat-foot">
              {missing === null ? (
                <ModelButton
                  offered={usable}
                  modelId={state.modelId}
                  effort={effort}
                  shared={shared}
                  hidden={hidden}
                  onChoose={controller.choose}
                  onEffort={controller.chooseEffort}
                  onLook={controller.look}
                  onDone={() => {
                    input.current?.focus();
                  }}
                />
              ) : (
                <span />
              )}
              {busy ? (
                <button
                  type="button"
                  className="secondary-button chat-stop"
                  onClick={() => {
                    controller.stop();
                    input.current?.focus();
                  }}
                >
                  <StopIcon size={14} />
                  {t("chat.stop")}
                </button>
              ) : (
                <button
                  type="button"
                  className="primary-button chat-send"
                  aria-label={t("chat.send")}
                  title={t("chat.send")}
                  disabled={question.trim() === "" || usable === null || state.modelId === null}
                  onClick={submit}
                >
                  <SendIcon />
                </button>
              )}
            </div>
          </div>
        )}
      </section>
    </>
  );
}
