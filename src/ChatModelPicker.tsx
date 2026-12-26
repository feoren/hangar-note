// The model a question goes to, and how thorough it is asked to be (ADR 0050): a small button in
// the chat, and the window over it with the models by provider. What it lists is decided in
// chatModels.ts. The list is read again while the window is open; rows keep their place, the
// focus stays on its row, and the window keeps its size.

import {
  memo,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import type { ChatModel, Effort, ModelsView } from "./chatApi";
import {
  EFFORT_NAME,
  effortSteps,
  modelSections,
  pickerBox,
  searchable,
  waitingProviders,
} from "./chatModels";
import { groupOf, type ModelGroup } from "./chatRules";
import { useT, type MessageKey } from "./i18n";
import {
  CheckIcon,
  ChevronDownIcon,
  CloudIcon,
  DesktopIcon,
  NetworkIcon,
  SearchIcon,
} from "./icons";
import { menuStep } from "./menuKeys";
import { Named } from "./Named";
import { endsComposition } from "./shortcuts";

/** Up to this height the window scrolls as a whole, as in styles.css. */
const SMALL = 360;

export type OfferedModels = Extract<ModelsView, { status: "ok" }>;

export const PLACE: Record<ModelGroup, MessageKey> = {
  here: "chat.placeHere",
  network: "chat.placeNetwork",
  cloud: "chat.placeCloud",
};

/** Always readable on the button when a text leaves this computer. */
const AWAY: Record<ModelGroup, MessageKey | null> = {
  here: null,
  network: "chat.shortNetwork",
  cloud: "chat.shortCloud",
};

const GOES: Record<ModelGroup, MessageKey> = {
  here: "chat.groupHereHint",
  network: "chat.groupNetworkHint",
  cloud: "chat.groupCloudHint",
};

const FIT: Partial<Record<NonNullable<ChatModel["fit"]>, MessageKey>> = {
  good: "chat.fitGood",
  slower: "chat.fitSlower",
  tooLarge: "chat.fitTooLarge",
};

export function PlaceIcon({ group, size = 14 }: { group: ModelGroup; size?: number }) {
  switch (group) {
    case "here":
      return <DesktopIcon size={size} />;
    case "network":
      return <NetworkIcon size={size} />;
    case "cloud":
      return <CloudIcon size={size} />;
  }
}

/** The providers that are not ready, small, each with its reason. */
export function WaitingProviders({ offered, shared }: { offered: OfferedModels; shared: boolean }) {
  const waiting = waitingProviders(offered.models, offered.providers, shared);
  if (waiting.length === 0) return null;
  return (
    <ul className="chat-waiting">
      {waiting.map(({ id, name, text }) => (
        <li key={id}>
          <Named text={text} name={name} />
        </li>
      ))}
    </ul>
  );
}

interface RowProps {
  model: ChatModel;
  heading: string;
  checked: boolean;
  /** The one row Tab leads to. */
  stop: boolean;
  onPick: (model: ChatModel) => void;
}

const Row = memo(function Row({ model, heading, checked, stop, onPick }: RowProps) {
  const t = useT();
  const fit = model.place === "cloud" ? undefined : FIT[model.fit ?? "unknown"];
  const source = model.place === "local" && model.source !== heading ? model.source : null;
  return (
    <button
      type="button"
      role="radio"
      className="picker-row"
      data-row={model.id}
      aria-checked={checked}
      tabIndex={stop ? 0 : -1}
      title={model.name}
      onClick={() => {
        onPick(model);
      }}
    >
      <span className="picker-check" aria-hidden="true">
        {checked && <CheckIcon size={14} />}
      </span>
      <span className="picker-name">{model.name}</span>
      {(source !== null || fit !== undefined) && (
        <span className="picker-hint">
          <span className="sr-only">, </span>
          {source !== null && <bdi>{source}</bdi>}
          {source !== null && fit !== undefined && " · "}
          {fit !== undefined && t(fit)}
        </span>
      )}
    </button>
  );
});

function EffortBar({
  model,
  effort,
  onEffort,
  onDone,
}: {
  model: ChatModel;
  effort: Effort | null;
  onEffort: (id: string, effort: Effort | null) => void;
  onDone: () => void;
}) {
  const t = useT();
  const name = useId();
  const steps = effortSteps(model);
  if (steps.length === 0) return null;
  const at = steps.indexOf(effort);
  const label = (step: Effort | null) =>
    t(step === null ? "chat.effortStandard" : EFFORT_NAME[step]);
  return (
    <fieldset className="picker-effort" aria-describedby={`${name}-hint`}>
      <legend>
        {t("chat.effort")}
        <span className="picker-effort-now" aria-hidden="true">
          {label(effort)}
        </span>
      </legend>
      <div className="effort-steps">
        {steps.map((step, index) => (
          <label
            key={step ?? "standard"}
            title={label(step)}
            className={[
              "effort-step",
              step === null && "standard",
              // The bar fills up to the level; "Default" is no level and fills nothing.
              (step === null ? effort === null : effort !== null && index <= at) && "filled",
              step === effort && "selected",
            ]
              .filter(Boolean)
              .join(" ")}
          >
            <input
              type="radio"
              name={name}
              checked={step === effort}
              onChange={() => {
                onEffort(model.id, step);
              }}
              onKeyDown={(event) => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                onDone();
              }}
            />
            <span>{label(step)}</span>
          </label>
        ))}
      </div>
      <p id={`${name}-hint`} className="picker-note">
        {t("chat.effortHint")}
      </p>
    </fieldset>
  );
}

interface PickerProps {
  offered: OfferedModels;
  modelId: string | null;
  effort: Effort | null;
  shared: boolean;
  anchor: HTMLElement;
  onChoose: (id: string) => void;
  onEffort: (id: string, effort: Effort | null) => void;
  /** `done`: on with the question; `back`: the focus returns to the button; `away`: it went. */
  onClose: (how: "done" | "back" | "away") => void;
}

function Picker(props: PickerProps) {
  const { offered, modelId, effort, shared, anchor, onChoose, onEffort, onClose } = props;
  const t = useT();
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState<ReadonlySet<string>>(() => new Set());
  const [focused, setFocused] = useState<string | null>(null);
  const [pinned] = useState(modelId);
  const { models, providers } = offered;
  const search = searchable(models, shared);
  const sections = useMemo(
    () => modelSections(models, providers, { shared, pinned, query: search ? query : "" }),
    [models, providers, shared, pinned, query, search],
  );
  const current = models.find((model) => model.id === modelId);
  const waiting = waitingProviders(models, providers, shared);
  const grows = waiting.length > 0 || sections.some((section) => section.rest.length > 0);

  // One Tab stop for the whole list: the row last focused, else the model in use, else the first.
  const keys = sections.flatMap(({ key, front, rest }) => [
    ...front.map((model) => model.id),
    ...(rest.length > 0 ? [`all:${key}`] : []),
    ...(open.has(key) ? rest.map((model) => model.id) : []),
  ]);
  const present = new Set(keys);
  const stop = [focused, modelId].find((key) => key !== null && present.has(key)) ?? keys[0];

  const place = useCallback(
    (natural: boolean) => {
      const element = box.current;
      if (element === null) return;
      if (natural) element.style.height = "auto";
      const at = pickerBox(
        anchor.getBoundingClientRect(),
        { width: window.innerWidth, height: window.innerHeight },
        element.offsetHeight,
        grows,
      );
      // An open note of the Paper look moves by a transform, and `fixed` then counts from the note
      // instead of the window: what lies between the two is taken off again.
      element.style.left = "0px";
      element.style.bottom = "0px";
      const zero = element.getBoundingClientRect();
      element.style.left = `${String(at.left - zero.left)}px`;
      element.style.bottom = `${String(at.bottom - (window.innerHeight - zero.bottom))}px`;
      element.style.width = `${String(at.width)}px`;
      element.style.height = `${String(at.height)}px`;
    },
    [anchor, grows],
  );
  // Measured once, and anew only when the window's own size changes: the list grows inside it.
  const placed = useRef(false);
  useLayoutEffect(() => {
    if (!placed.current) {
      placed.current = true;
      // The width first: the height depends on it.
      place(true);
      place(true);
      const chosen = list.current?.querySelector<HTMLElement>('[aria-checked="true"]');
      chosen?.scrollIntoView({ block: "nearest" });
      const first = list.current?.querySelector<HTMLElement>("[data-row]");
      // In a small sticky note the search would push the chosen model out of sight.
      const start = window.innerHeight > SMALL ? field.current : null;
      (start ?? chosen ?? first ?? box.current)?.focus({ preventScroll: true });
    }
    const onResize = () => {
      place(true);
    };
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("resize", onResize);
    };
  }, [place]);

  // The row with the focus can go with its provider: the keys keep working from the window.
  const within = useRef(true);
  useLayoutEffect(() => {
    if (within.current && document.activeElement === document.body) {
      box.current?.focus({ preventScroll: true });
    }
  });
  // The bar for the levels comes and goes under the list and must not cover the chosen row.
  useLayoutEffect(() => {
    const active = document.activeElement;
    if (active instanceof HTMLElement && list.current?.contains(active) === true) {
      active.scrollIntoView({ block: "nearest" });
    }
  }, [modelId]);

  const close = useRef(onClose);
  useEffect(() => {
    close.current = onClose;
  });
  // Not when the window blurs, unlike a menu: the person may have gone to start a provider.
  useEffect(() => {
    const onDown = (event: MouseEvent) => {
      const { target } = event;
      if (target instanceof Node && (box.current?.contains(target) || anchor.contains(target))) {
        return;
      }
      within.current = false;
      close.current("away");
    };
    window.addEventListener("mousedown", onDown);
    return () => {
      window.removeEventListener("mousedown", onDown);
    };
  }, [anchor]);

  // A second click on the chosen model says "this one": a double click chooses and closes.
  const inUse = useRef(modelId);
  useEffect(() => {
    inUse.current = modelId;
  });
  const pick = useCallback(
    (model: ChatModel) => {
      if (inUse.current === model.id) close.current("done");
      else onChoose(model.id);
    },
    [onChoose],
  );

  const step = (key: string, from: Element | null) => {
    const rows = Array.from(list.current?.querySelectorAll<HTMLElement>("[data-row]") ?? []);
    const next = menuStep(
      key,
      rows.findIndex((row) => row === from),
      rows.length,
    );
    if (next === null) return false;
    rows[next]?.focus();
    return true;
  };

  const row = (model: ChatModel, heading: string) => (
    <Row
      key={model.id}
      model={model}
      heading={heading}
      checked={model.id === modelId}
      stop={model.id === stop}
      onPick={pick}
    />
  );

  return (
    <div
      ref={box}
      className="chat-picker"
      role="dialog"
      aria-label={t("chat.model")}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || endsComposition(event.nativeEvent)) return;
        event.preventDefault();
        event.stopPropagation();
        if (query !== "" && event.target === field.current) setQuery("");
        else onClose("back");
      }}
      onBlur={(event) => {
        const to = event.relatedTarget;
        if (!(to instanceof Node) || event.currentTarget.contains(to) || anchor.contains(to)) {
          return;
        }
        within.current = false;
        onClose("away");
      }}
    >
      {search && (
        <label className="search picker-search">
          <SearchIcon />
          <input
            ref={field}
            type="search"
            value={query}
            maxLength={100}
            placeholder={t("chat.searchModel")}
            aria-label={t("chat.searchModel")}
            onChange={(event) => {
              setQuery(event.target.value);
              if (list.current) list.current.scrollTop = 0;
            }}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown") {
                event.preventDefault();
                step("ArrowDown", null);
              }
            }}
          />
        </label>
      )}
      <p className="sr-only" role="status">
        {query.trim() !== "" &&
          t("chat.modelsFound", {
            count: sections.reduce((sum, section) => sum + section.front.length, 0),
          })}
      </p>
      <div className="picker-list" ref={list}>
        <div
          role="radiogroup"
          aria-label={t("chat.model")}
          onFocus={(event) => {
            setFocused(event.target.getAttribute("data-row"));
          }}
          onKeyDown={(event) => {
            const { key } = event;
            if (event.ctrlKey || event.altKey || event.metaKey) return;
            // Typing on a row searches, as in a list of the system.
            if (key.length === 1 && key !== " " && field.current !== null) field.current.focus();
            else if (step(key, document.activeElement)) event.preventDefault();
          }}
        >
          {sections.map(({ key, name, group, front, rest }, index) => {
            const all = open.has(key);
            const head = `${id}-${String(index)}`;
            return (
              <div key={key} role="group" aria-labelledby={head} className="picker-section">
                <p id={head} className={`picker-head ${group}`}>
                  <span className="picker-provider">{name}</span>
                  <span className="sr-only">, </span>
                  <span className="picker-goes">
                    <PlaceIcon group={group} />
                    {t(GOES[group])}
                  </span>
                </p>
                {front.map((model) => row(model, name))}
                {rest.length > 0 && (
                  <button
                    type="button"
                    className="picker-row picker-all"
                    data-row={`all:${key}`}
                    aria-expanded={all}
                    tabIndex={stop === `all:${key}` ? 0 : -1}
                    onClick={() => {
                      const next = new Set(open);
                      if (!next.delete(key)) next.add(key);
                      setOpen(next);
                    }}
                  >
                    <span className="picker-check" aria-hidden="true">
                      <ChevronDownIcon size={12} />
                    </span>
                    {t("chat.allModels", { count: front.length + rest.length })}
                  </button>
                )}
                {all && <div className="picker-rest">{rest.map((model) => row(model, name))}</div>}
              </div>
            );
          })}
        </div>
        {keys.length === 0 && (
          <p className="picker-note">
            {t(query.trim() !== "" ? "chat.noMatch" : shared ? "chat.teamOnly" : "chat.noModels")}
          </p>
        )}
        {query.trim() === "" && (
          <>
            {shared && keys.length > 0 && <p className="picker-note">{t("chat.teamOnly")}</p>}
            {offered.truncated === true && <p className="picker-note">{t("chat.listTruncated")}</p>}
            <WaitingProviders offered={offered} shared={shared} />
          </>
        )}
      </div>
      <div className="picker-foot">
        {current && (
          <EffortBar
            model={current}
            effort={effort}
            onEffort={onEffort}
            onDone={() => {
              onClose("done");
            }}
          />
        )}
        <button
          type="button"
          className="secondary-button picker-done"
          onClick={() => {
            onClose("done");
          }}
        >
          {t("chat.done")}
        </button>
      </div>
    </div>
  );
}

export function ModelButton({
  offered,
  modelId,
  effort,
  shared,
  hidden,
  onChoose,
  onEffort,
  onLook,
  onDone,
}: {
  /** `null`: the list is still on its way. */
  offered: OfferedModels | null;
  modelId: string | null;
  effort: Effort | null;
  shared: boolean;
  /** The note is rolled up or shows its preview: the window with the list closes. */
  hidden: boolean;
  onChoose: (id: string) => void;
  onEffort: (id: string, effort: Effort | null) => void;
  /** The window with the list opened or closed. */
  onLook: (open: boolean) => void;
  /** The person has chosen: on with the question. */
  onDone: () => void;
}) {
  const t = useT();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  if (hidden && anchor !== null) setAnchor(null);
  const current = offered?.models.find((model) => model.id === modelId);
  const level = effort === null ? null : t(EFFORT_NAME[effort]);
  const shown = anchor !== null;
  useEffect(() => {
    if (!shown) return;
    onLook(true);
    return () => {
      onLook(false);
    };
  }, [shown, onLook]);

  if (offered === null) return <span className="chat-model-wait">{t("chat.loadingModels")}</span>;
  const place = current && t(PLACE[groupOf(current)]);
  const short = current && AWAY[groupOf(current)];
  const away = short ? t(short) : null;
  return (
    <>
      <button
        type="button"
        className={current ? "chat-model" : "chat-model wanted"}
        aria-haspopup="dialog"
        aria-expanded={shown}
        aria-label={
          current &&
          [t("chat.model"), current.name, away ?? place, level].filter(Boolean).join(", ")
        }
        title={current && `${current.name}, ${place ?? ""}`}
        onClick={(event) => {
          setAnchor(shown ? null : event.currentTarget);
        }}
      >
        {current && <PlaceIcon group={groupOf(current)} />}
        <span className="chat-model-name">{current?.name ?? t("chat.chooseModel")}</span>
        {away !== null && <span className="chat-model-place">· {away}</span>}
        {level !== null && <span className="chat-model-effort">· {level}</span>}
        <ChevronDownIcon size={12} />
      </button>
      {anchor !== null && (
        <Picker
          offered={offered}
          modelId={modelId}
          effort={effort}
          shared={shared}
          anchor={anchor}
          onChoose={onChoose}
          onEffort={onEffort}
          onClose={(how) => {
            setAnchor(null);
            if (how === "back") anchor.focus();
            if (how === "done") onDone();
          }}
        />
      )}
    </>
  );
}
