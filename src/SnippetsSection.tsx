// "Text snippets" in the settings (ADR 0072): the person's keys and texts, added and changed in one
// small form, deleted with an "Undo" beside them. An empty list shows one example to take over;
// nothing is made unasked.

import { useEffect, useId, useState } from "react";

import {
  createSnippet,
  deleteSnippet,
  listSnippets,
  restoreSnippet,
  updateSnippet,
  type Snippet,
} from "./api";
import { createDeleteGuard } from "./deleteGuard";
import { errorMessage } from "./errors";
import { useT, type MessageKey } from "./i18n";
import { PencilIcon, TrashIcon } from "./icons";
import { endsComposition } from "./shortcuts";
import { cleanKey, MAX_SNIPPET_KEY, MAX_SNIPPET_TEXT, validKey, validText } from "./snippets";

interface Draft {
  /** `null` for a new snippet. */
  id: string | null;
  key: string;
  text: string;
}

function failedText(error: unknown): MessageKey {
  return errorMessage(error, "action")?.key ?? "error.failed";
}

export function SnippetsSection() {
  const t = useT();
  const ids = useId();
  const [list, setList] = useState<Snippet[] | null>(null);
  const [newer, setNewer] = useState(false);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [deleted, setDeleted] = useState<Snippet | null>(null);
  const [failed, setFailed] = useState<MessageKey | null>(null);
  const [deletes] = useState(() => createDeleteGuard());

  const load = () =>
    listSnippets().then((answer) => {
      setList(answer.snippets);
      setNewer(answer.newer);
    });

  useEffect(() => {
    let live = true;
    listSnippets().then(
      (answer) => {
        if (!live) return;
        setList(answer.snippets);
        setNewer(answer.newer);
      },
      (error: unknown) => {
        if (!live) return;
        setList([]);
        setFailed(failedText(error));
      },
    );
    return () => {
      live = false;
    };
  }, []);

  const edit = (next: Draft | null) => {
    setDraft(next);
    setFailed(null);
  };

  /** What is wrong with the form, said before the backend is asked. */
  const fault = (next: Draft): MessageKey | null => {
    if (!validKey(next.key)) return "snippets.invalidKey";
    if (!validText(next.text)) return "snippets.invalidText";
    const key = cleanKey(next.key).toLowerCase();
    return (list ?? []).some((each) => each.id !== next.id && each.key.toLowerCase() === key)
      ? "snippets.exists"
      : null;
  };

  const save = (next: Draft) => {
    const wrong = fault(next);
    if (wrong !== null) {
      setFailed(wrong);
      return;
    }
    const key = cleanKey(next.key);
    const saved =
      next.id === null ? createSnippet(key, next.text) : updateSnippet(next.id, key, next.text);
    saved
      .then(load)
      .then(() => {
        edit(null);
        setDeleted(null);
      })
      .catch((error: unknown) => {
        setFailed(failedText(error));
      });
  };

  const remove = (snippet: Snippet) => {
    if (!deletes.begin()) return;
    deleteSnippet(snippet.id)
      .then(load)
      .then(() => {
        setDeleted(snippet);
        edit(null);
      })
      .catch((error: unknown) => {
        setFailed(failedText(error));
      })
      .finally(deletes.end);
  };

  const undo = (snippet: Snippet) => {
    restoreSnippet(snippet.id)
      .then(load)
      .then(() => {
        setDeleted(null);
        setFailed(null);
      })
      .catch((error: unknown) => {
        setFailed(failedText(error));
      });
  };

  const form = (current: Draft) => (
    <form
      className="snippet-form"
      onSubmit={(event) => {
        event.preventDefault();
        save(current);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || endsComposition(event.nativeEvent)) return;
        event.preventDefault();
        event.stopPropagation();
        edit(null);
      }}
    >
      <label className="field">
        <span>{t("snippets.key")}</span>
        <span className="snippet-key-field">
          <span aria-hidden="true">;</span>
          <input
            autoFocus
            value={current.key}
            maxLength={MAX_SNIPPET_KEY + 1}
            spellCheck={false}
            autoComplete="off"
            aria-invalid={failed === "snippets.invalidKey" || failed === "snippets.exists"}
            aria-describedby={failed === null ? undefined : `${ids}-fault`}
            onChange={(event) => {
              setDraft({ ...current, key: event.target.value });
              setFailed(null);
            }}
          />
        </span>
      </label>
      <label className="field">
        <span>{t("snippets.text")}</span>
        <textarea
          rows={4}
          value={current.text}
          maxLength={MAX_SNIPPET_TEXT}
          aria-invalid={failed === "snippets.invalidText"}
          aria-describedby={`${ids}-placeholders`}
          onChange={(event) => {
            setDraft({ ...current, text: event.target.value });
            setFailed(null);
          }}
        />
      </label>
      <p className="field-hint" id={`${ids}-placeholders`}>
        {t("snippets.placeholders")}
      </p>
      <div className="snippet-actions">
        <button type="submit" className="primary-button">
          {t("snippets.save")}
        </button>
        <button
          type="button"
          className="secondary-button"
          onClick={() => {
            edit(null);
          }}
        >
          {t("snippets.cancel")}
        </button>
      </div>
    </form>
  );

  const example = { id: null, key: t("snippets.exampleKey"), text: t("snippets.exampleText") };

  return (
    <fieldset className="field snippets">
      <legend>{t("snippets.title")}</legend>
      <p className="field-hint">{t("snippets.hint")}</p>
      {newer && <p className="field-hint">{t("snippets.newer")}</p>}
      {list !== null && list.length === 0 && draft === null && !newer && (
        <div className="snippet-example">
          <p>
            <code>;{example.key}</code> <span aria-hidden="true">→</span>{" "}
            <span className="snippet-preview">{example.text}</span>
          </p>
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              edit(example);
            }}
          >
            {t("snippets.useExample")}
          </button>
        </div>
      )}
      {list !== null && list.length > 0 && (
        <ul className="snippet-list">
          {list.map((snippet) =>
            draft?.id === snippet.id ? (
              <li key={snippet.id}>{form(draft)}</li>
            ) : (
              <li key={snippet.id} className="snippet-row">
                <code className="snippet-key">;{snippet.key}</code>
                <span className="snippet-preview">{snippet.text}</span>
                {!newer && (
                  <>
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={t("snippets.edit", { key: snippet.key })}
                      title={t("snippets.edit", { key: snippet.key })}
                      onClick={() => {
                        edit({ id: snippet.id, key: snippet.key, text: snippet.text });
                      }}
                    >
                      <PencilIcon />
                    </button>
                    <button
                      type="button"
                      className="icon-button"
                      aria-label={t("snippets.delete", { key: snippet.key })}
                      title={t("snippets.delete", { key: snippet.key })}
                      onClick={() => {
                        remove(snippet);
                      }}
                    >
                      <TrashIcon />
                    </button>
                  </>
                )}
              </li>
            ),
          )}
        </ul>
      )}
      {draft !== null && draft.id === null && form(draft)}
      {draft === null && !newer && list !== null && (
        <button
          type="button"
          className="secondary-button snippet-new"
          onClick={() => {
            edit({ id: null, key: "", text: "" });
          }}
        >
          {t("snippets.new")}
        </button>
      )}
      {deleted !== null && (
        <p className="templates-deleted" role="status">
          {t("snippets.deleted", { key: deleted.key })}{" "}
          <button
            type="button"
            className="secondary-button"
            onClick={() => {
              undo(deleted);
            }}
          >
            {t("notes.undo")}
          </button>
        </p>
      )}
      {failed !== null && (
        <p className="notes-message error-text" id={`${ids}-fault`} role="alert">
          {t(failed)}
        </p>
      )}
    </fieldset>
  );
}
