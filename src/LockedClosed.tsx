// The locked notes while they are closed (ADR 0053): before the first set-up, the new code, Windows
// Hello, unlocking, and why it does not go. Always one card with one step. What is typed here lives
// in these parts alone; the page throws them away with every cover.

import { useId, useRef, useState, type ReactNode, type RefObject } from "react";

import { useT } from "./i18n";
import { LockIcon } from "./icons";
import {
  placesToOpen,
  setUpElsewhere,
  type LockedArea,
  type LockedScreen,
  type LockedView,
} from "./lockedArea";
import type { SetUp, VaultRow } from "./lockedNotes";
import { LockedProblem, LockedToldLine } from "./LockedNotices";
import { closedText, codeText } from "./lockedTexts";

interface Props {
  area: LockedArea;
  view: LockedView;
  screen: LockedScreen;
}

function Card({ title, children }: { title?: string; children: ReactNode }) {
  return (
    <div className="locked-card">
      <span className="locked-card-mark" aria-hidden="true">
        <LockIcon size={22} />
      </span>
      {title !== undefined && <h2>{title}</h2>}
      {children}
    </div>
  );
}

export function LockedClosed({ area, view, screen }: Props) {
  const t = useT();
  const { status } = view;
  const waiting = view.busy !== null;
  // "Set up anew" beside a place that is there already: a step of its own, never the first.
  const [anew, setAnew] = useState(false);
  const elsewhere = status !== null && setUpElsewhere(status);
  const setUpAnew = elsewhere && (
    <button
      type="button"
      className="link-button"
      disabled={waiting}
      onClick={() => {
        area.dismiss();
        setAnew(true);
      }}
    >
      {t("locked.setUpNew")}
    </button>
  );
  const lookAgain = (
    <div className="locked-actions">
      <button
        type="button"
        className="secondary-button"
        data-locked-focus=""
        disabled={waiting}
        onClick={() => void area.refresh()}
      >
        {t("locked.lookAgain")}
      </button>
    </div>
  );
  const next =
    view.target === null ? null : (
      <p className="muted">{t("locked.next", { title: view.target.title })}</p>
    );

  switch (anew && elsewhere && (screen === "unlock" || screen === "closed") ? "intro" : screen) {
    case "loading":
      return null;
    case "failed":
      return (
        <Card>
          <LockedProblem code={view.problem} />
          <div className="locked-actions">
            <button
              type="button"
              className="primary-button"
              data-locked-focus=""
              onClick={() => void area.show()}
            >
              {t("notes.retry")}
            </button>
          </div>
        </Card>
      );
    case "intro":
      return (
        <Card>
          <p>{t("locked.introWhat")}</p>
          <p>
            <strong>{t("locked.introLost")}</strong>
          </p>
          <p>{t("locked.introKeep")}</p>
          {elsewhere && <p>{t("locked.startOverNew")}</p>}
          {next}
          <LockedProblem code={view.problem} />
          <div className="locked-actions">
            {elsewhere && (
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  setAnew(false);
                }}
              >
                {t("sharedNotes.cancel")}
              </button>
            )}
            <button
              type="button"
              className="primary-button"
              data-locked-focus=""
              disabled={waiting}
              onClick={() => void area.beginSetUp()}
            >
              {t("locked.setUp")}
            </button>
          </div>
        </Card>
      );
    case "code":
      return view.setUp === null ? null : <Code area={area} view={view} setUp={view.setUp} />;
    case "hello":
      return <Hello area={area} view={view} />;
    case "unwatched":
      return (
        <Card>
          <p>{t("locked.errNotWatched")}</p>
          <LockedToldLine told={view.told} />
          <LockedProblem code={view.problem} />
          {lookAgain}
        </Card>
      );
    case "closed":
      return (
        <Card>
          {status !== null && <p>{t(closedText(status))}</p>}
          <LockedProblem code={view.problem} />
          {lookAgain}
          {setUpAnew}
          {status !== null && status.home.is !== "none" && <Lost area={area} busy={waiting} />}
        </Card>
      );
    case "unlock":
      return status === null ? null : (
        <Unlock area={area} view={view} places={placesToOpen(status)} setUpAnew={setUpAnew}>
          {next}
        </Unlock>
      );
    case "open":
      return null;
  }
}

function Code({ area, view, setUp }: { area: LockedArea; view: LockedView; setUp: SetUp }) {
  const t = useT();
  const ids = useId();
  const [checking, setChecking] = useState(false);
  const [notice, setNotice] = useState("");
  const [typed, setTyped] = useState<[string, string]>(["", ""]);
  const first = useRef<HTMLInputElement>(null);
  const waiting = view.busy !== null;

  if (!checking) {
    return (
      <Card title={t("locked.codeTitle")}>
        <output className="shared-code locked-code" aria-label={t("locked.codeTitle")} data-no-copy>
          {setUp.code.split("-").map((group, index) => (
            <span key={index} className="shared-code-group">
              {group}
            </span>
          ))}
        </output>
        <p>{t("locked.codeText")}</p>
        <p>{t("locked.introKeep")}</p>
        <div className="locked-row">
          <button
            type="button"
            className="secondary-button"
            data-locked-focus=""
            onClick={() => {
              setNotice("");
              void area.copyCode().then((copied) => {
                if (copied) setNotice(t("sharedNotes.codeCopied"));
              });
            }}
          >
            {t("sharedNotes.copyCode")}
          </button>
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              setNotice("");
              void area.saveCode(t("locked.codeHeading")).then((file) => {
                if (file?.is === "saved")
                  setNotice(t("sharedNotes.codeSaved", { path: file.path }));
                else if (file?.is === "not-there") setNotice(t("locked.codeNotThere"));
              });
            }}
          >
            {t("sharedNotes.saveCode")}
          </button>
        </div>
        <p className="locked-told" role="status">
          {notice}
        </p>
        <LockedProblem code={view.problem} />
        <div className="locked-actions">
          <button
            type="button"
            className="secondary-button"
            onClick={() => void area.cancelSetUp()}
          >
            {t("sharedNotes.cancel")}
          </button>
          <button
            type="button"
            className="primary-button"
            onClick={() => {
              setNotice("");
              area.dismiss();
              setChecking(true);
            }}
          >
            {t("sharedNotes.continue")}
          </button>
        </div>
      </Card>
    );
  }

  return (
    <Card title={t("locked.checkTitle")}>
      <form
        autoComplete="off"
        onSubmit={(event) => {
          event.preventDefault();
          const [one, two] = typed;
          if (one.trim() === "" || two.trim() === "" || waiting) return;
          setTyped(["", ""]);
          first.current?.focus();
          void area.finishSetUp(one.trim(), two.trim());
        }}
      >
        <p>{t("locked.checkText")}</p>
        <div className="locked-groups" data-no-copy>
          {setUp.asked.map((group, index) => (
            <div key={group}>
              <label className="shared-dialog-label" htmlFor={`${ids}-${String(index)}`}>
                {t("locked.group", { number: group + 1 })}
              </label>
              <input
                ref={index === 0 ? first : undefined}
                id={`${ids}-${String(index)}`}
                className="shared-code-input"
                type="text"
                maxLength={8}
                autoFocus={index === 0}
                {...PLAIN_FIELD}
                value={typed[index] ?? ""}
                onChange={(event) => {
                  const { value } = event.currentTarget;
                  setTyped(([one, two]) => (index === 0 ? [value, two] : [one, value]));
                }}
              />
            </div>
          ))}
        </div>
        <LockedProblem code={view.problem} />
        <div className="locked-actions">
          <button
            type="button"
            className="link-button locked-start"
            onClick={() => {
              setTyped(["", ""]);
              area.dismiss();
              setChecking(false);
            }}
          >
            {t("locked.showCode")}
          </button>
          <button
            type="submit"
            className="primary-button"
            disabled={waiting || typed.some((group) => group.trim() === "")}
          >
            {t("locked.finish")}
          </button>
        </div>
      </form>
    </Card>
  );
}

/** Nothing suggests, learns or corrects what is typed into it. */
const PLAIN_FIELD = {
  autoComplete: "off",
  autoCorrect: "off",
  autoCapitalize: "off",
  spellCheck: false,
} as const;

/** While Windows shows its own window: what it is about, and the way out. */
function Asking({ area }: { area: LockedArea }) {
  const t = useT();
  return (
    <div className="locked-asking">
      <p role="status">{t("locked.helloAsks")}</p>
      <p className="muted">{t("locked.helloHint")}</p>
      <div className="locked-actions">
        <button
          type="button"
          className="secondary-button"
          data-locked-focus=""
          onClick={() => {
            area.cancelPrompt();
          }}
        >
          {t("sharedNotes.cancel")}
        </button>
      </div>
    </div>
  );
}

function Hello({ area, view }: { area: LockedArea; view: LockedView }) {
  const t = useT();
  const unconfirmed = view.hello === "unconfirmed";
  const waiting = view.busy !== null;
  const code = (
    <button
      key="code"
      type="button"
      className={unconfirmed ? "primary-button" : "secondary-button"}
      data-locked-focus={unconfirmed ? "" : undefined}
      disabled={waiting}
      onClick={() => {
        area.codeOnly();
      }}
    >
      {t("locked.codeOnly")}
    </button>
  );
  if (view.busy === "device") {
    return (
      <Card title={t("locked.helloTitle")}>
        <Asking area={area} />
      </Card>
    );
  }
  return (
    <Card key={view.hello} title={t("locked.helloTitle")}>
      {unconfirmed ? (
        <p role="alert">{t("locked.helloUnconfirmed")}</p>
      ) : (
        <>
          <p>{t("locked.helloText")}</p>
          <p className="muted">{t("locked.helloHint")}</p>
          <LockedProblem code={view.problem} />
        </>
      )}
      <div className="locked-actions">
        {unconfirmed ? (
          <>
            <button
              type="button"
              className="secondary-button"
              disabled={waiting}
              onClick={() => void area.addHelloAnyway()}
            >
              {t("locked.helloAnyway")}
            </button>
            {code}
          </>
        ) : (
          <>
            {code}
            <button
              type="button"
              className="primary-button"
              data-locked-focus=""
              disabled={waiting}
              onClick={() => void area.addHello()}
            >
              {t("locked.helloUse")}
            </button>
          </>
        )}
      </div>
    </Card>
  );
}

interface UnlockProps {
  area: LockedArea;
  view: LockedView;
  places: VaultRow[];
  /** Instead of the help for a lost code, while no place here is the one for new notes. */
  setUpAnew: ReactNode;
  children: ReactNode;
}

function Unlock({ area, view, places, setUpAnew, children }: UnlockProps) {
  const t = useT();
  const ids = useId();
  const [chosen, setChosen] = useState<string | null>(null);
  const [typing, setTyping] = useState(false);
  const [code, setCode] = useState("");
  const field = useRef<HTMLInputElement>(null);
  const place = places.find((row) => row.vault === chosen) ?? places[0];
  if (place === undefined) return null;
  const waiting = view.busy !== null;
  // After Hello did not work every sentence says to type the code, so its field is there.
  const failed = view.problem !== null && view.problem !== "late";
  const fieldShown = !place.device || typing || (failed && codeText(view.problem ?? "") !== null);
  const nameOf = (row: VaultRow, index: number) =>
    row.trust === "home"
      ? t("locked.placeHome", { count: row.notes })
      : t(row.trust === "read-only" ? "locked.placeFormer" : "locked.placeOther", {
          number: index,
          count: row.notes,
        });

  if (view.busy === "device") {
    return (
      <Card>
        <Asking area={area} />
      </Card>
    );
  }
  return (
    <Card>
      <p>{t(setUpAnew ? "locked.already" : "locked.closed")}</p>
      {children}
      <LockedToldLine told={view.told} />
      {places.length > 1 && (
        <div className="locked-field">
          <label className="shared-dialog-label" htmlFor={`${ids}-place`}>
            {t("locked.place")}
          </label>
          <select
            id={`${ids}-place`}
            value={place.vault}
            onChange={(event) => {
              setChosen(event.currentTarget.value);
              setCode("");
              area.dismiss();
            }}
          >
            {places.map((row, index) => (
              <option key={row.vault} value={row.vault}>
                {nameOf(row, places[0]?.trust === "home" ? index : index + 1)}
              </option>
            ))}
          </select>
        </div>
      )}
      {place.device && (
        <button
          type="button"
          className={fieldShown ? "secondary-button locked-wide" : "primary-button locked-wide"}
          data-locked-focus={fieldShown ? undefined : ""}
          disabled={waiting}
          onClick={() => void area.unlockDevice(place.vault)}
        >
          {t("locked.unlockHello")}
        </button>
      )}
      {fieldShown ? (
        <CodeForm
          id={`${ids}-code`}
          field={field}
          code={code}
          onCode={setCode}
          waiting={waiting}
          start={typing}
          label={t(setUpAnew ? "locked.openWithCode" : "locked.typeCode")}
          onSubmit={(typed) => void area.unlockCode(place.vault, typed)}
        />
      ) : (
        <button
          type="button"
          className="link-button"
          onClick={() => {
            setTyping(true);
          }}
        >
          {t("locked.typeCode")}
        </button>
      )}
      <LockedProblem code={view.problem} />
      {setUpAnew || <Lost area={area} busy={waiting} />}
    </Card>
  );
}

function CodeForm(props: {
  id: string;
  field: RefObject<HTMLInputElement | null>;
  code: string;
  onCode: (code: string) => void;
  waiting: boolean;
  /** Asked for by a click: the cursor goes into it. */
  start: boolean;
  label: string;
  onSubmit: (code: string) => void;
}) {
  const t = useT();
  const { id, field, code, onCode, waiting, start, label, onSubmit } = props;
  return (
    <form
      className="locked-field"
      autoComplete="off"
      data-no-copy
      onSubmit={(event) => {
        event.preventDefault();
        const typed = code.trim();
        if (typed === "" || waiting) return;
        // Gone from the page before anything is asked.
        onCode("");
        field.current?.focus();
        onSubmit(typed);
      }}
    >
      <label className="shared-dialog-label" htmlFor={id}>
        {label}
      </label>
      <div className="locked-code-row">
        <input
          ref={field}
          id={id}
          className="shared-code-input"
          type="text"
          maxLength={80}
          autoFocus={start}
          data-locked-focus=""
          {...PLAIN_FIELD}
          value={code}
          onChange={(event) => {
            onCode(event.currentTarget.value);
          }}
        />
        <button type="submit" className="primary-button" disabled={waiting || code.trim() === ""}>
          {t("sharedNotes.unlockButton")}
        </button>
      </div>
    </form>
  );
}

/** Help for a lost code, folded away: starting over is the last thing to find by accident. */
function Lost({ area, busy }: { area: LockedArea; busy: boolean }) {
  const t = useT();
  return (
    <details className="locked-lost">
      <summary>{t("locked.lost")}</summary>
      <p>{t("locked.lostText")}</p>
      <button
        type="button"
        className="secondary-button"
        disabled={busy}
        onClick={() => {
          area.askStartOver();
        }}
      >
        {t("locked.startOver")}
      </button>
    </details>
  );
}
