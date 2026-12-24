// The settings' section "Dictation" (ADR 0049), as Hangar's: one switch; while it is on, the key
// and the language, then the two speech models. A model is downloaded only after the question
// that names it, its size and its source.

import { useCallback, useEffect, useId, useRef, useState } from "react";

import {
  cancelDictationInstall,
  dictationStatus,
  installDictationModel,
  onDictationStatus,
  removeDictationModel,
  setDictationPrefs,
} from "./api";
import {
  DICTATION_LANGUAGES,
  DICTATION_MODELS,
  EMPTY_DICTATION_STATUS,
  type DictationModel,
  type DictationPrefs,
  type DictationStatus,
} from "./dictation";
import { LANGUAGE_NAMES, useT, type Language, type MessageKey } from "./i18n";
import { DICTATION_KEYS, dictationKeyName } from "./shortcuts";
import { dictation, useDictationView } from "./useDictation";
import { formatBytes } from "./versions";

const MODEL_NAMES: Record<DictationModel, MessageKey> = {
  base: "dictation.modelBase",
  small: "dictation.modelSmall",
};

const MODEL_HELP: Record<DictationModel, MessageKey> = {
  base: "dictation.modelBaseHelp",
  small: "dictation.modelSmallHelp",
};

const FAILURE_TEXT: Record<string, MessageKey> = {
  download: "dictation.downloadFailed",
  storage: "dictation.storageFailed",
  busy: "dictation.busy",
};

/** The status for `model`; the backend's signal carries nothing, each one reads it again. */
function useStatus(model: DictationModel): DictationStatus {
  const [status, setStatus] = useState(EMPTY_DICTATION_STATUS);
  /** Answers may come in another order than asked: only the newest counts. */
  const asked = useRef(0);
  const read = useCallback(() => {
    asked.current += 1;
    const ticket = asked.current;
    dictationStatus(model).then(
      (answer) => {
        if (ticket === asked.current) setStatus(answer);
      },
      () => undefined,
    );
  }, [model]);
  useEffect(() => {
    read();
    // A microphone plugged in meanwhile shows when the window gets the focus again.
    window.addEventListener("focus", read);
    const listening = onDictationStatus(read).catch(() => null);
    return () => {
      window.removeEventListener("focus", read);
      void listening.then((stop) => stop?.());
    };
  }, [read]);
  return status;
}

export function DictationSettings({ language }: { language: Language }) {
  const t = useT();
  const { prefs } = useDictationView();
  const status = useStatus(prefs.model);
  const [consent, setConsent] = useState<DictationModel | null>(null);
  const [failure, setFailure] = useState<{ model: DictationModel | null; text: MessageKey } | null>(
    null,
  );
  const hintId = useId();
  const modelTitle = useId();
  const confirm = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (consent !== null) confirm.current?.focus();
  }, [consent]);

  const fail = (model: DictationModel | null) => (error: unknown) => {
    const text = typeof error === "string" ? FAILURE_TEXT[error] : undefined;
    setFailure({ model, text: text ?? "dictation.storageFailed" });
  };
  const change = (patch: Partial<DictationPrefs>) => {
    setFailure(null);
    setDictationPrefs({ ...prefs, ...patch }).then((saved) => {
      dictation.setPrefs(saved);
    }, fail(null));
  };
  const install = (model: DictationModel) => {
    setConsent(null);
    change({ model });
    installDictationModel(model).catch(fail(model));
  };

  const downloading = status.state.kind === "downloading" ? status.state : null;
  const busy = status.state.kind === "downloading" || status.state.kind === "busy";
  const sizeOf = (model: DictationModel) => {
    const bytes = status.models.find((info) => info.id === model)?.bytes;
    return bytes === undefined ? "" : formatBytes(bytes, language);
  };
  const keyName = dictationKeyName(prefs.key, t, true);
  // An older processor cannot run the recognition: said, and nothing to switch on or download.
  const unsupported = status.state.kind === "unsupported";

  return (
    <>
      <section className="field">
        <label className="check-field">
          <input
            type="checkbox"
            checked={prefs.enabled}
            disabled={unsupported && !prefs.enabled}
            aria-describedby={hintId}
            onChange={(event) => {
              change({ enabled: event.target.checked });
            }}
          />
          {t("dictation.enabled")}
        </label>
        <span className="field-hint" id={hintId}>
          {t("dictation.enabledHint", { key: keyName })} {t("dictation.limit")}
        </span>
        {unsupported && <p className="field-hint error-text">{t("dictation.unsupported")}</p>}
        {failure?.model === null && (
          <p className="field-hint error-text" role="alert">
            {t(failure.text)}
          </p>
        )}
      </section>

      {prefs.enabled && !unsupported && (
        <>
          <label className="field">
            <span>{t("dictation.key")}</span>
            <select
              value={prefs.key}
              onChange={(event) => {
                const key = DICTATION_KEYS.find((each) => each === event.target.value);
                if (key !== undefined) change({ key });
              }}
            >
              {DICTATION_KEYS.map((each) => (
                <option key={each} value={each}>
                  {dictationKeyName(each, t)}
                </option>
              ))}
            </select>
          </label>
          <label className="field">
            <span>{t("dictation.language")}</span>
            <select
              value={prefs.language}
              onChange={(event) => {
                const chosen = DICTATION_LANGUAGES.find((each) => each === event.target.value);
                if (chosen !== undefined) change({ language: chosen });
              }}
            >
              {DICTATION_LANGUAGES.map((each) => (
                <option key={each} value={each}>
                  {each === "auto" ? t("dictation.languageAuto") : LANGUAGE_NAMES[each]}
                </option>
              ))}
            </select>
            <span className="field-hint">{t("dictation.languageHint")}</span>
          </label>

          <section className="field" aria-labelledby={modelTitle}>
            <span id={modelTitle}>{t("dictation.model")}</span>
            {!status.microphone && <p className="field-hint">{t("dictation.noMicrophoneSetup")}</p>}
            <div className="dictation-models" role="radiogroup" aria-labelledby={modelTitle}>
              {DICTATION_MODELS.map((model) => {
                const info = status.models.find((each) => each.id === model);
                const loading = downloading?.model === model ? downloading : null;
                return (
                  <div
                    key={model}
                    className="dictation-model"
                    data-selected={prefs.model === model}
                  >
                    <label>
                      <input
                        type="radio"
                        name="dictation-model"
                        checked={prefs.model === model}
                        onChange={() => {
                          change({ model });
                        }}
                      />
                      <span>
                        {t(MODEL_NAMES[model])} <span className="muted">({sizeOf(model)})</span>
                        <span className="field-hint">{t(MODEL_HELP[model])}</span>
                      </span>
                    </label>
                    <div className="dictation-model-actions">
                      {loading !== null ? (
                        <>
                          <progress
                            max={1}
                            value={loading.progress}
                            aria-label={t("dictation.downloading")}
                          />
                          <span className="muted">
                            {t("dictation.percent", {
                              count: String(Math.round(loading.progress * 100)),
                            })}
                          </span>
                          <button
                            type="button"
                            className="secondary-button"
                            onClick={() => {
                              cancelDictationInstall().catch(fail(model));
                            }}
                          >
                            {t("dictation.cancel")}
                          </button>
                        </>
                      ) : info?.installed === true ? (
                        info.shared ? (
                          <span className="muted">{t("dictation.fromHangar")}</span>
                        ) : (
                          <button
                            type="button"
                            className="secondary-button"
                            disabled={busy}
                            onClick={() => {
                              setFailure(null);
                              removeDictationModel(model).catch(fail(model));
                            }}
                          >
                            {t("dictation.remove")}
                          </button>
                        )
                      ) : info === undefined || !status.microphone || consent === model ? null : (
                        <button
                          type="button"
                          className="secondary-button"
                          disabled={busy}
                          onClick={() => {
                            setFailure(null);
                            setConsent(model);
                          }}
                        >
                          {t("dictation.download")}
                        </button>
                      )}
                    </div>
                    {consent === model && status.microphone && (
                      <div className="dictation-consent">
                        <strong>
                          {t("dictation.consentTitle", {
                            name: t(MODEL_NAMES[model]),
                            size: sizeOf(model),
                          })}
                        </strong>
                        <span className="field-hint">
                          {t("dictation.consentBody", { source: status.source })}
                        </span>
                        <div>
                          <button
                            ref={confirm}
                            type="button"
                            className="secondary-button"
                            onClick={() => {
                              install(model);
                            }}
                          >
                            {t("dictation.consentYes")}
                          </button>
                          <button
                            type="button"
                            className="secondary-button"
                            onClick={() => {
                              setConsent(null);
                            }}
                          >
                            {t("dictation.cancel")}
                          </button>
                        </div>
                      </div>
                    )}
                    <p className="field-hint error-text" role="status">
                      {failure?.model === model ? t(failure.text) : ""}
                    </p>
                  </div>
                );
              })}
            </div>
          </section>
        </>
      )}
    </>
  );
}
