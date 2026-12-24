// The chat at the foot of an open note (ADR 0050): the question, the model, and what became of the
// answer. The proposal itself stands in the note (editorChat.ts). The course of a chat lives in
// chatController.ts; this file only draws it. It stays mounted while its note is open, so the
// history lasts that long, and renders nothing while the panel is closed. A proposal that waits
// keeps the panel there: nothing but "Keep" or "Discard" decides about it. So does a run or a
// question while the note stops offering the chat: what waits never vanishes without a word.

import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";

import { chatBackend, type ChatModel, type ModelsView } from "./chatApi";
import {
  createChatController,
  LONG_NOTE_CHARS,
  type ChatHost,
  type ChatState,
} from "./chatController";
import { visible } from "./hiddenChars";
import { useT, type MessageKey } from "./i18n";
import { ChevronDownIcon, CloseIcon, SendIcon, SparkleIcon } from "./icons";
import { allowed, groupOf, lostText, unavailableText, type ModelGroup } from "./chatRules";
import { PopupMenu, type MenuItem } from "./PopupMenu";
import { chatShortcutLabel, currentPlatform, matchChatShortcut } from "./shortcuts";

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

const GROUPS: readonly { group: ModelGroup; title: MessageKey; hint: MessageKey }[] = [
  { group: "here", title: "chat.groupHere", hint: "chat.groupHereHint" },
  { group: "network", title: "chat.groupNetwork", hint: "chat.groupNetworkHint" },
  { group: "cloud", title: "chat.groupCloud", hint: "chat.groupCloudHint" },
];

const PLACE: Record<ModelGroup, MessageKey> = {
  here: "chat.placeHere",
  network: "chat.placeNetwork",
  cloud: "chat.placeCloud",
};

const FIT: Partial<Record<NonNullable<ChatModel["fit"]>, MessageKey>> = {
  good: "chat.fitGood",
  slower: "chat.fitSlower",
  tooLarge: "chat.fitTooLarge",
};

function Dot({ model }: { model: ChatModel }) {
  const tone = groupOf(model) === "cloud" ? "cloud" : (model.fit ?? "unknown");
  return <span className={`chat-dot ${tone}`} aria-hidden="true" />;
}

function ModelButton({
  models,
  modelId,
  shared,
  truncated,
  onChoose,
}: {
  models: Extract<ModelsView, { status: "ok" }>["models"];
  modelId: string | null;
  shared: boolean;
  truncated: boolean;
  onChoose: (id: string) => void;
}) {
  const t = useT();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const current = models.find((model) => model.id === modelId);
  const items = (): MenuItem[] => {
    const list: MenuItem[] = [];
    for (const { group, title, hint } of GROUPS) {
      const members = models.filter((model) => groupOf(model) === group);
      if (members.length === 0) continue;
      list.push({
        type: "custom",
        key: `head-${group}`,
        content: (
          <p className="menu-heading chat-group">
            {t(title)}
            <span>{shared && group !== "here" ? t("chat.teamOnly") : t(hint)}</span>
          </p>
        ),
      });
      for (const model of members) {
        const fit = group === "cloud" ? undefined : FIT[model.fit ?? "unknown"];
        list.push({
          type: "action",
          key: model.id,
          label: model.name,
          hint: [model.source, fit && t(fit)].filter(Boolean).join(" · "),
          ariaLabel: [model.name, model.source, t(PLACE[group]), fit && t(fit)]
            .filter(Boolean)
            .join(", "),
          leading: <Dot model={model} />,
          checked: model.id === modelId,
          radio: true,
          disabled: !allowed(model, shared),
          run: () => {
            onChoose(model.id);
          },
        });
      }
    }
    list.push({
      type: "custom",
      key: "note",
      content: (
        <p className="chat-menu-note">
          {t("chat.listNote")} {truncated && t("chat.listTruncated")}
        </p>
      ),
    });
    return list;
  };
  return (
    <>
      <button
        type="button"
        className="chat-model"
        aria-haspopup="menu"
        aria-expanded={anchor !== null}
        disabled={models.length === 0}
        onClick={(event) => {
          setAnchor(anchor === null ? event.currentTarget : null);
        }}
      >
        {current && <Dot model={current} />}
        <span className="chat-model-name">{current?.name ?? t("chat.chooseModel")}</span>
        {current && <span className="chat-model-place">{t(PLACE[groupOf(current)])}</span>}
        <ChevronDownIcon size={12} />
      </button>
      {anchor !== null && (
        <PopupMenu
          items={items}
          label={t("chat.model")}
          anchor={anchor}
          align="start"
          onClose={() => {
            setAnchor(null);
          }}
        />
      )}
    </>
  );
}

/** What a proposal does, to be read before it is kept. */
function proposalLines(t: ReturnType<typeof useT>, state: ChatState): string[] {
  if (state.phase.kind !== "proposal") return [];
  const { lost, places } = state.phase;
  const lines = [t("chat.changes", { count: places })];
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
        ...proposalLines(t, state),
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
  onOpenChange: (open: boolean) => void;
  /** The note cannot show it now (rolled up, preview): the chat stays as it is, unseen. */
  hidden?: boolean | undefined;
}

export function NoteChat(props: NoteChatProps) {
  const { host, shared, offered, open, onOpenChange, hidden = false } = props;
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
  const log = useRef<HTMLDivElement>(null);
  const { phase, entries, models, problem } = state;
  const busy = phase.kind === "starting" || phase.kind === "writing";
  // Opened and no longer offered, the panel stays for what it holds, until it is closed.
  const holds = phase.kind !== "idle" || entries.length > 0 || problem !== null;
  const shown = state.undecided || (open && (offered || holds));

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

  const reachable = offered || shown;
  useEffect(() => {
    if (!reachable) return;
    const onKey = (event: KeyboardEvent) => {
      if (!matchChatShortcut(event, PLATFORM) || behindDialog(anchor.current)) return;
      event.preventDefault();
      event.stopPropagation();
      onOpenChange(hidden ? true : !open);
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
    };
  }, [reachable, open, hidden, onOpenChange]);

  // The focus follows the person, never the run: the question after opening, and again after a
  // run only when the focus is in the chat already. It never lands on "Keep".
  useEffect(() => {
    if (open && !hidden) input.current?.focus();
  }, [open, hidden]);
  const wasBusy = useRef(false);
  const stop = useRef<HTMLButtonElement>(null);
  // Noted before the panel is drawn anew: "Stop" goes with the run and takes the focus with it.
  const onStop = useRef(false);
  useEffect(
    () =>
      controller.subscribe(() => {
        onStop.current = stop.current !== null && document.activeElement === stop.current;
      }),
    [controller],
  );
  useEffect(() => {
    if (
      wasBusy.current &&
      !busy &&
      (onStop.current || section.current?.contains(document.activeElement))
    ) {
      input.current?.focus();
    }
    wasBusy.current = busy;
  }, [busy]);
  useEffect(() => {
    if (phase.kind === "consent") consent.current?.focus();
  }, [phase.kind]);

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
  const missing = models?.status === "unavailable" ? models.reason : null;
  const needsHangar = missing === "unreachable" || missing === "notInstalled";
  const lost = phase.kind === "proposal" ? lostText(t, phase.lost) : null;
  const current = usable?.models.find((model) => model.id === state.modelId);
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
          event.preventDefault();
          event.stopPropagation();
          // One step each: the run, then the panel. A proposal is not thrown away by a key.
          if (busy) controller.stop();
          else if (phase.kind === "consent") controller.decline();
          else if (phase.kind !== "proposal") onOpenChange(false);
        }}
      >
        <p className="sr-only" role="status">
          {announcement(t, state)}
        </p>
        <div className={phase.kind === "proposal" ? "chat-body deciding" : "chat-body"}>
          {entries.length > 0 && (
            <div className="chat-log" ref={log}>
              {entries.map((entry) => (
                <div key={entry.mark} className="chat-turn">
                  <p className="chat-question">{entry.question}</p>
                  {entry.reply !== "" && <p className="chat-reply">{visible(entry.reply)}</p>}
                  {entry.status !== null && <p className="chat-status">{t(entry.status)}</p>}
                  {entry.cut && <p className="chat-problem">{t("chat.incomplete")}</p>}
                  {entry.outcome !== null && (
                    <p className="chat-status">
                      {t(entry.outcome === "kept" ? "chat.kept" : "chat.discarded")}
                    </p>
                  )}
                </div>
              ))}
            </div>
          )}
          {busy && (
            <p className="chat-status chat-working" aria-hidden="true">
              {t(phase.kind === "writing" && phase.thinking ? "chat.thinking" : "chat.writing")}
            </p>
          )}
          {unchecked && <p className="chat-problem">{t("chat.lengthUnchecked")}</p>}
          {problem && !said && <p className="chat-problem">{t(problem.key, problem.params)}</p>}
          {missing !== null && (
            <div className="chat-box">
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
          {usable?.models.length === 0 && <p className="chat-problem">{t("chat.noModels")}</p>}
          {lost !== null && <p className="chat-problem chat-lost">{lost}</p>}
          {proposalLines(t, state).map((line) => (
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
            aria-describedby="chat-consent-text"
          >
            <p id="chat-consent-text">
              {[
                t(phase.network ? "chat.consentNetwork" : "chat.consentCloud", {
                  name: phase.source,
                }),
                t("chat.consentLasts"),
                phase.history === null
                  ? ""
                  : t(phase.history ? "chat.consentHistoryAlong" : "chat.consentHistoryStays"),
              ].join(" ")}
            </p>
            <div className="chat-actions">
              <button
                type="button"
                className="secondary-button"
                disabled={state.agreeing}
                onClick={() => {
                  controller.decline();
                  input.current?.focus();
                }}
              >
                {t("chat.cancel")}
              </button>
              <button
                type="button"
                className="primary-button"
                disabled={state.agreeing}
                onClick={() => {
                  input.current?.focus();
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
          <div className="chat-actions chat-decide">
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
        )}
        {note.selected && !busy && phase.kind !== "proposal" && usable !== null && (
          <p className="chat-status chat-selection">
            {t("chat.selectionOnly")}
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
              if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
              event.preventDefault();
              submit();
            }}
          />
        )}
        <div className="chat-foot">
          {usable ? (
            <ModelButton
              models={usable.models}
              modelId={state.modelId}
              shared={shared}
              truncated={usable.truncated === true}
              onChoose={controller.choose}
            />
          ) : (
            <span />
          )}
          <span className="chat-actions">
            {busy ? (
              <button
                ref={stop}
                type="button"
                className="secondary-button"
                onClick={() => {
                  controller.stop();
                  input.current?.focus();
                }}
              >
                {t("chat.stop")}
              </button>
            ) : missing !== null ? null : (
              <button
                type="button"
                className="icon-button"
                aria-label={t("chat.send")}
                title={t("chat.send")}
                disabled={question.trim() === "" || usable === null || state.modelId === null}
                onClick={submit}
              >
                <SendIcon />
              </button>
            )}
            <button
              type="button"
              className="icon-button"
              aria-label={t("chat.close")}
              title={t("chat.close")}
              onClick={() => {
                onOpenChange(false);
              }}
            >
              <CloseIcon />
            </button>
          </span>
        </div>
      </section>
    </>
  );
}
