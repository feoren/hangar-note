// "Ask your notes" (ADR 0070): the question at the foot, above it the passages that would be sent,
// then the answer with its numbered notes. The course lives in askController.ts, the models in the
// chat's own button. Text from notes and from a model is only ever set as text: no link or image
// of an answer loads or opens anything, only the app's numbers are buttons.

import { useEffect, useLayoutEffect, useRef, useSyncExternalStore } from "react";

import "./ask.css";
import type { Passage, Preview, Source } from "./askApi";
import type { AskController, AskState, AskTurn } from "./askController";
import { answerNote, cited, citeParts, noteTitle, placeOf } from "./askRules";
import { ModelButton, PlaceIcon, WaitingProviders } from "./ChatModelPicker";
import { effortFor } from "./chatModels";
import { allowed, unavailableText, type ModelGroup } from "./chatRules";
import { visible } from "./hiddenChars";
import { useT, type MessageKey } from "./i18n";
import { BackIcon, SendIcon, StopIcon } from "./icons";
import { Named } from "./Named";
import { endsComposition } from "./shortcuts";

const GOES: Record<ModelGroup, MessageKey> = {
  here: "chat.groupHereHint",
  network: "chat.groupNetworkHint",
  cloud: "chat.groupCloudHint",
};

const ROLES: Record<Preview["messages"][number]["role"], MessageKey> = {
  system: "ask.roleSystem",
  user: "ask.roleUser",
  assistant: "ask.roleAssistant",
};

type Open = (source: Source, passage: Passage) => void;

export interface AskPageProps {
  controller: AskController;
  /** New notes can be written now. */
  canSave: boolean;
  onOpen: Open;
  /** A new private note with this text and title, made by the person's click only. */
  onSave: (text: string, title: string) => void;
  onBack: () => void;
}

function openFirst(source: Source, onOpen: Open) {
  onOpen(source, source.passages[0] ?? { line: 0, text: "" });
}

function Passages({ source, onOpen }: { source: Source; onOpen: Open }) {
  const t = useT();
  return (
    <ul className="ask-passages">
      {source.passages.map((passage, index) => (
        <li key={index}>
          <button
            type="button"
            className="ask-passage"
            title={t("ask.openSource", { n: source.n, title: source.title })}
            onClick={() => {
              onOpen(source, passage);
            }}
          >
            {visible(passage.text)}
          </button>
        </li>
      ))}
    </ul>
  );
}

function Tags({ source }: { source: Source }) {
  const t = useT();
  return (
    <span className="ask-tags">
      {source.project !== null && <span className="ask-tag">{source.project}</span>}
      {source.archived && <span className="ask-tag">{t("archive.title")}</span>}
      {source.cut && <span className="ask-tag">{t("ask.cut")}</span>}
    </span>
  );
}

/** The question before it goes to a provider for the first time. */
function Consent({
  source,
  network,
  controller,
}: {
  source: string;
  network: boolean;
  controller: AskController;
}) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    box.current?.focus();
  }, []);
  return (
    <div
      ref={box}
      className="ask-consent"
      role="alertdialog"
      tabIndex={-1}
      aria-label={t("ask.consentTitle")}
      aria-describedby="ask-consent-text"
    >
      <p id="ask-consent-text">
        <Named text={network ? "ask.consentNetwork" : "ask.consentCloud"} name={source} />{" "}
        {t("chat.consentLasts")}
      </p>
      <div className="ask-buttons">
        <button type="button" className="secondary-button" onClick={controller.decline}>
          {t("chat.cancel")}
        </button>
        <button
          type="button"
          className="primary-button"
          onClick={() => {
            void controller.agree();
          }}
        >
          {t("chat.consentYes")}
        </button>
      </div>
    </div>
  );
}

/** What would be sent, before it is. */
function Review({
  preview,
  controller,
  state,
}: {
  preview: Preview;
  controller: AskController;
  state: AskState;
}) {
  const t = useT();
  const head = useRef<HTMLHeadingElement>(null);
  const included = preview.sources.filter((source) => !preview.excluded.includes(source.n));
  const group = placeOf(preview);
  const { phase, problem, choosing } = state;
  const fixed = phase.kind !== "review";
  // Not `disabled`: the button keeps the focus while its click is answered.
  const blocked = fixed || choosing || included.length === 0;
  useEffect(() => {
    head.current?.focus({ preventScroll: true });
    head.current?.scrollIntoView({ block: "start" });
  }, []);
  return (
    <section className="ask-card ask-review" aria-labelledby="ask-review">
      <h2 id="ask-review" ref={head} tabIndex={-1}>
        <Named text="ask.reviewTitle" name={`${preview.provider} \u00b7 ${state.model}`} />
      </h2>
      <p className="ask-asked">{state.question}</p>
      <p className={`ask-goes ${group}`}>
        <PlaceIcon group={group} />
        {t(GOES[group])}
      </p>
      <p className="ask-muted">{t("ask.reviewHint")}</p>
      <ol className="ask-sources">
        {preview.sources.map((source) => {
          const on = !preview.excluded.includes(source.n);
          return (
            <li key={source.n} className={on ? "ask-source" : "ask-source off"}>
              <label>
                <input
                  type="checkbox"
                  checked={on}
                  disabled={fixed}
                  onChange={(event) => {
                    void controller.include(source, event.target.checked);
                  }}
                />
                <span className="ask-number">{source.n}</span>
                <span className="ask-source-title">{source.title}</span>
              </label>
              <Tags source={source} />
              {on && (
                <ul className="ask-passages">
                  {source.passages.map((passage, index) => (
                    <li key={index}>
                      {/* Scrolls when long: reachable by keyboard. */}
                      <blockquote className="ask-passage" tabIndex={0}>
                        {visible(passage.text)}
                      </blockquote>
                    </li>
                  ))}
                </ul>
              )}
              {source.matched.length > 0 && (
                <p className="ask-muted">{t("ask.found", { words: source.matched.join(", ") })}</p>
              )}
            </li>
          );
        })}
      </ol>
      {preview.turns > 0 && <p className="ask-muted">{t("ask.turns", { count: preview.turns })}</p>}
      {preview.more > 0 && <p className="ask-muted">{t("ask.more", { count: preview.more })}</p>}
      {preview.partial && <p className="ask-muted">{t("ask.partial")}</p>}
      <details className="ask-full">
        <summary>{t("ask.fullText")}</summary>
        {preview.messages.map((message, index) => (
          <div key={index}>
            <p className="ask-muted">{t(ROLES[message.role])}</p>
            <pre tabIndex={0}>{visible(message.content)}</pre>
          </div>
        ))}
      </details>
      <div className="ask-actions">
        {problem && <p className="ask-problem">{t(problem.key, problem.params)}</p>}
        {included.length === 0 && <p className="ask-problem">{t("ask.none")}</p>}
        {phase.kind === "consent" ? (
          <Consent source={phase.source} network={phase.network} controller={controller} />
        ) : (
          <div className="ask-buttons">
            <button type="button" className="secondary-button" onClick={controller.dismiss}>
              {t("chat.cancel")}
            </button>
            <button
              type="button"
              className="primary-button"
              aria-disabled={blocked}
              onClick={() => {
                if (!blocked) void controller.send();
              }}
            >
              {t("ask.sendTo", { name: preview.provider })}
            </button>
          </div>
        )}
      </div>
    </section>
  );
}

function SourceRows({ sources, onOpen }: { sources: Source[]; onOpen: Open }) {
  const t = useT();
  return sources.map((source) => (
    <li key={source.n} className="ask-source">
      <button
        type="button"
        className="ask-open"
        onClick={() => {
          openFirst(source, onOpen);
        }}
      >
        <span className="ask-number">{source.n}</span>
        <span className="ask-source-title">{source.title}</span>
      </button>
      <Tags source={source} />
      <details>
        <summary>{t("ask.passages")}</summary>
        <Passages source={source} onOpen={onOpen} />
      </details>
    </li>
  ));
}

function Turn({
  turn,
  writing,
  canSave,
  onOpen,
  onSave,
}: {
  turn: AskTurn;
  writing: boolean;
  canSave: boolean;
  onOpen: Open;
  onSave: (text: string, title: string) => void;
}) {
  const t = useT();
  const sent = new Map(turn.sources.map((source) => [source.n, source]));
  const named = new Set(cited(turn.reply, new Set(sent.keys())));
  const used = turn.sources.filter((source) => named.has(source.n));
  const others = turn.sources.filter((source) => !named.has(source.n));
  return (
    <article className="ask-turn">
      <h2 className="ask-question">{turn.question}</h2>
      {turn.reply !== "" && (
        <p className="ask-reply">
          {citeParts(visible(turn.reply), new Set(sent.keys())).map((part, index) => {
            if ("text" in part) return <span key={index}>{part.text}</span>;
            const source = sent.get(part.cite);
            if (source === undefined) return null;
            return (
              <button
                key={index}
                type="button"
                className="ask-cite"
                aria-label={t("ask.openSource", { n: source.n, title: source.title })}
                title={source.title}
                onClick={() => {
                  openFirst(source, onOpen);
                }}
              >
                {part.cite}
              </button>
            );
          })}
        </p>
      )}
      {turn.status !== null && <p className="ask-problem">{t(turn.status)}</p>}
      <details className="ask-sent">
        <summary>
          <PlaceIcon group={turn.place} />
          {t("ask.sentTo", { name: turn.provider, count: turn.sources.length })}
        </summary>
        <p className="ask-muted">{t(GOES[turn.place])}</p>
      </details>
      {/* Only once the answer is there: until then it stays in sight itself. */}
      {!writing && used.length > 0 && (
        <ol className="ask-sources" aria-label={t("ask.sources")}>
          <SourceRows sources={used} onOpen={onOpen} />
        </ol>
      )}
      {!writing && others.length > 0 && (
        <details className="ask-others">
          <summary>{t("ask.others", { count: others.length })}</summary>
          <ol className="ask-sources">
            <SourceRows sources={others} onOpen={onOpen} />
          </ol>
        </details>
      )}
      {!writing && turn.reply !== "" && canSave && (
        <div className="ask-buttons">
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              onSave(
                answerNote(turn.question, turn.reply, turn.sources, t("ask.sources")),
                noteTitle(turn.question, t("ask.noteName")),
              );
            }}
          >
            {t("ask.saveNote")}
          </button>
        </div>
      )}
    </article>
  );
}

function Waiting({ label }: { label: MessageKey }) {
  const t = useT();
  return (
    <p className="ask-muted" aria-hidden="true">
      <span className="chat-dots">
        <span />
        <span />
        <span />
      </span>
      {t(label)}
    </p>
  );
}

/** What a screen reader hears: the steps, never the streaming text. */
function announcement(t: ReturnType<typeof useT>, state: AskState): string {
  if (state.problem) return t(state.problem.key, state.problem.params);
  if (state.nothing) return t("ask.nothing");
  if (state.emptied) return t("ask.emptied");
  const last = state.turns.at(-1);
  switch (state.phase.kind) {
    case "preparing":
      return t("ask.searching");
    case "writing":
      return t("ask.writing");
    case "starting":
      return state.phase.quiet ? t("ask.writing") : "";
    case "review":
      return t("ask.reviewHint");
    case "idle":
      if (!last) return "";
      return [visible(last.reply), last.status === null ? "" : t(last.status)]
        .filter(Boolean)
        .join(" ");
    default:
      return "";
  }
}

/** The passages the card shows now, if it shows. */
function cardOf({ phase }: AskState): Preview | null {
  if (phase.kind === "review" || phase.kind === "consent") return phase.preview;
  if (phase.kind === "preparing") return phase.preview ?? null;
  return phase.kind === "starting" && !phase.quiet ? phase.preview : null;
}

export function AskPage({ controller, canSave, onOpen, onSave, onBack }: AskPageProps) {
  const t = useT();
  const state = useSyncExternalStore(controller.subscribe, controller.get);
  const chat = useSyncExternalStore(controller.chat.subscribe, controller.chat.get);
  const { phase, turns, problem, nothing, draft } = state;
  const input = useRef<HTMLTextAreaElement>(null);
  const scroll = useRef<HTMLDivElement>(null);
  const busy = phase.kind === "preparing" || phase.kind === "starting" || phase.kind === "writing";

  useEffect(() => {
    controller.chat.watch();
    input.current?.focus();
    const tell = () => {
      controller.chat.rest(document.hidden);
    };
    document.addEventListener("visibilitychange", tell);
    return () => {
      document.removeEventListener("visibilitychange", tell);
      controller.chat.close();
    };
  }, [controller]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || endsComposition(event)) return;
      event.preventDefault();
      // One step each: the run, the question, the page.
      const { kind } = controller.get().phase;
      if (kind === "writing" || kind === "starting" || kind === "preparing") controller.stop();
      else if (kind === "consent") controller.decline();
      else if (kind === "review") controller.dismiss();
      else onBack();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
    };
  }, [controller, onBack]);

  // Sent, agreed, stopped or answered: what held the focus is gone, the question field takes it.
  const before = useRef(phase.kind);
  useLayoutEffect(() => {
    const was = before.current;
    before.current = phase.kind;
    if (was === "idle" || (phase.kind !== "idle" && phase.kind !== "writing")) return;
    const active = document.activeElement;
    if (active === null || active === document.body) input.current?.focus();
  }, [phase.kind]);

  // The answer is followed only while the person stands at the end, and never so far that its
  // question and beginning leave the window.
  const last = turns.at(-1);
  const follows = useRef(true);
  const seen = useRef(turns.length);
  useLayoutEffect(() => {
    const element = scroll.current;
    const turn = element?.querySelector(".ask-turn:last-of-type");
    const fresh = turns.length > seen.current;
    seen.current = turns.length;
    if (!element || !turn || (!fresh && (phase.kind !== "writing" || !follows.current))) return;
    const top =
      turn.getBoundingClientRect().top - element.getBoundingClientRect().top + element.scrollTop;
    element.scrollTop = Math.min(element.scrollHeight - element.clientHeight, top);
    follows.current = true;
  }, [turns.length, last?.reply, phase.kind]);

  const usable = chat.models?.status === "ok" ? chat.models : null;
  const missing = chat.models?.status === "unavailable" ? chat.models.reason : null;
  const needsHangar =
    missing === "unreachable" || missing === "notInstalled" || problem?.key === "ask.needsHangar";
  const current = usable?.models.find((model) => model.id === chat.modelId);
  const effort = current ? effortFor(current, chat.efforts, usable?.efforts ?? {}) : null;
  const none = usable?.models.some((model) => allowed(model, false)) === false;
  const shown = cardOf(state);
  // Without the card: the question and how it goes, at the end of what is there.
  const quiet = phase.kind === "starting" && phase.quiet;
  const waiting = shown === null && (phase.kind === "preparing" || quiet);
  const message = shown === null && problem?.key !== "ask.needsHangar" ? problem : null;
  const pending = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    pending.current?.scrollIntoView({ block: "nearest" });
  }, [phase.kind, nothing, problem]);
  // After the question and its line, so that the button to start Hangar is what stays in sight.
  const hangar = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    hangar.current?.scrollIntoView({ block: "nearest" });
  }, [phase.kind, problem, needsHangar]);
  const submit = () => {
    void controller.ask(draft);
  };

  return (
    <>
      <header className="pane-head">
        <button
          type="button"
          className="icon-button"
          aria-label={t("notes.back")}
          title={t("notes.back")}
          onClick={onBack}
        >
          <BackIcon />
        </button>
        <h1>{t("ask.title")}</h1>
        {turns.length > 0 && (
          <button type="button" className="secondary-button ask-reset" onClick={controller.reset}>
            {t("ask.newChat")}
          </button>
        )}
      </header>
      <div className="ask-page">
        <p className="sr-only" role="status">
          {announcement(t, state)}
        </p>
        <div
          className="ask-scroll"
          ref={scroll}
          onScroll={(event) => {
            const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
            follows.current = scrollHeight - scrollTop - clientHeight < 40;
          }}
        >
          <div className="ask-column">
            {state.emptied && <p className="ask-card">{t("ask.emptied")}</p>}
            {turns.length === 0 && phase.kind === "idle" && nothing === null && (
              <div className="ask-hello">
                <p>{t("ask.hello")}</p>
                <p className="ask-muted">{t("ask.helloHint")}</p>
                <p className="ask-muted">{t("ask.never")}</p>
              </div>
            )}
            {turns.map((turn) => (
              <Turn
                key={turn.mark}
                turn={turn}
                writing={phase.kind === "writing" && turn === last}
                canSave={canSave}
                onOpen={onOpen}
                onSave={onSave}
              />
            ))}
            {(waiting || nothing !== null || message !== null) && (
              <div className="ask-pending" ref={pending}>
                {(waiting || nothing !== null) && (
                  <h2 className="ask-question">{state.question}</h2>
                )}
                {waiting && <Waiting label={quiet ? "ask.writing" : "ask.searching"} />}
                {nothing !== null && (
                  <div className="ask-card">
                    <p>
                      <strong>{t("ask.nothing")}</strong>
                    </p>
                    <p className="ask-muted">
                      {t(state.includeArchive ? "ask.nothingHintArchived" : "ask.nothingHint")}
                    </p>
                    {nothing.partial && <p className="ask-muted">{t("ask.partial")}</p>}
                  </div>
                )}
                {message !== null && (
                  <p className="ask-problem">{t(message.key, message.params)}</p>
                )}
              </div>
            )}
            {phase.kind === "preparing" && shown !== null && <Waiting label="ask.searching" />}
            {phase.kind === "writing" && (
              <Waiting label={phase.thinking ? "chat.thinking" : "ask.writing"} />
            )}
            {shown !== null && <Review preview={shown} controller={controller} state={state} />}
            {(missing !== null || needsHangar) && (
              <div className="ask-card ask-hangar" ref={hangar}>
                <p>
                  {t(
                    needsHangar || missing === null ? "ask.needsHangar" : unavailableText(missing),
                  )}
                </p>
                {needsHangar && (
                  <button
                    type="button"
                    className="primary-button"
                    onClick={() => {
                      void controller.chat.startHangar();
                    }}
                  >
                    {t("chat.startHangar")}
                  </button>
                )}
              </div>
            )}
            {chat.problem?.key === "chat.startFailed" && (
              <p className="ask-problem">{t("chat.startFailed")}</p>
            )}
            {none && (
              <div className="ask-card">
                <p>{t("chat.noModels")}</p>
                <WaitingProviders offered={usable} shared={false} />
              </div>
            )}
          </div>
        </div>
        <div className="ask-foot">
          <div className="ask-column">
            <div className="chat-card">
              <textarea
                ref={input}
                className="chat-input"
                rows={1}
                maxLength={4000}
                value={draft}
                readOnly={busy}
                aria-label={t("ask.question")}
                placeholder={t("ask.placeholder")}
                onChange={(event) => {
                  controller.setDraft(event.target.value);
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
              <div className="chat-foot">
                {missing === null ? (
                  <ModelButton
                    offered={usable}
                    modelId={chat.modelId}
                    effort={effort}
                    shared={false}
                    hidden={false}
                    onChoose={controller.chat.choose}
                    onEffort={controller.chat.chooseEffort}
                    onLook={controller.chat.look}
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
                    aria-label={t("ask.send")}
                    title={t("ask.send")}
                    disabled={
                      draft.trim() === "" ||
                      // Already shown below: the button under the passages sends it.
                      (shown !== null && draft.trim() === state.question) ||
                      current === undefined ||
                      phase.kind === "consent"
                    }
                    onClick={submit}
                  >
                    <SendIcon />
                  </button>
                )}
              </div>
            </div>
            <label className="ask-archive">
              <input
                type="checkbox"
                checked={state.includeArchive}
                // Not `disabled`: the box keeps the focus while the notes are looked through.
                aria-disabled={busy}
                onChange={(event) => {
                  if (busy) return;
                  controller.setArchive(event.target.checked);
                }}
              />
              {t("ask.archive")}
            </label>
          </div>
        </div>
      </div>
    </>
  );
}
