// "Templates" in the settings (ADR 0015): what a new note for today starts with, and the person's
// own templates, renamed in place and deleted with an "Undo" beside them. Templates are saved from
// a note's menu ("Save as template"), so this section only keeps them in order.

import { useEffect, useState } from "react";

import {
  deleteTemplate,
  listTemplates,
  renameTemplate,
  restoreTemplate,
  type DeletedTemplate,
  type Template,
  type TodayTemplate,
} from "./api";
import { createDeleteGuard } from "./deleteGuard";
import { errorMessage } from "./errors";
import { useT, type MessageKey } from "./i18n";
import { TrashIcon } from "./icons";
import { ownTemplates } from "./templates";
import { endsComposition } from "./shortcuts";

/** The longest name a template may have (`MAX_TEMPLATE_NAME_CHARS` in templates.rs). */
const MAX_TEMPLATE_NAME_LENGTH = 40;

function failedText(error: unknown): MessageKey {
  return errorMessage(error, "action")?.key ?? "templates.readOnly";
}

export function TemplatesSection({
  todayTemplate,
  onTodayTemplate,
}: {
  todayTemplate: TodayTemplate;
  onTodayTemplate: (next: TodayTemplate) => void;
}) {
  const t = useT();
  const [list, setList] = useState<Template[] | null>(null);
  /** The template deleted last and its name, for "Undo". */
  const [deleted, setDeleted] = useState<{ taken: DeletedTemplate; name: string } | null>(null);
  const [failed, setFailed] = useState<MessageKey | null>(null);
  /** Counts refused renames, so the fields are made anew with the stored names. */
  const [round, setRound] = useState(0);
  const [deletes] = useState(() => createDeleteGuard());

  useEffect(() => {
    let live = true;
    listTemplates()
      .then((value) => {
        if (live) setList(ownTemplates(value));
      })
      .catch(() => {
        if (live) setList([]);
      });
    return () => {
      live = false;
    };
  }, []);

  const rename = (template: Template, name: string) => {
    const next = name.trim();
    if (next === template.name) return;
    renameTemplate(template.id, next)
      .then((saved) => {
        setList((old) => old?.map((each) => (each.id === saved.id ? saved : each)) ?? old);
        setFailed(null);
      })
      .catch((e: unknown) => {
        // The field shows the stored name again: a new key makes it anew.
        setRound((n) => n + 1);
        setFailed(failedText(e));
      });
  };

  const remove = (template: Template) => {
    if (!deletes.begin()) return;
    deleteTemplate(template.id)
      .then((taken) => {
        setList((old) => old?.filter((each) => each.id !== template.id) ?? old);
        setDeleted({ taken, name: template.name });
        setFailed(null);
      })
      .catch((e: unknown) => {
        setFailed(failedText(e));
      })
      .finally(deletes.end);
  };

  const undo = () => {
    if (deleted === null) return;
    restoreTemplate(deleted.taken.id)
      .then(() => listTemplates())
      .then((value) => {
        setList(ownTemplates(value));
        setDeleted(null);
        setFailed(null);
      })
      .catch((e: unknown) => {
        setFailed(failedText(e));
      });
  };

  return (
    <>
      <label className="field">
        <span>{t("templates.todayStart")}</span>
        <select
          value={todayTemplate}
          onChange={(event) => {
            onTodayTemplate(event.target.value === "day-plan" ? "day-plan" : "blank");
          }}
        >
          <option value="blank">{t("templates.todayBlank")}</option>
          <option value="day-plan">{t("templates.todayPlan")}</option>
        </select>
      </label>
      <fieldset className="field templates">
        <legend>{t("templates.own")}</legend>
        {list !== null && list.length === 0 && deleted === null && (
          <p className="field-hint">{t("templates.empty")}</p>
        )}
        {list !== null && list.length > 0 && (
          <ul className="template-list">
            {list.map((template) => (
              <li
                key={`${template.id}\n${template.name}\n${String(round)}`}
                className="template-row"
              >
                <input
                  aria-label={t("templates.nameOf", { name: template.name })}
                  defaultValue={template.name}
                  maxLength={MAX_TEMPLATE_NAME_LENGTH}
                  onKeyDown={(event) => {
                    if (endsComposition(event.nativeEvent)) return;
                    if (event.key === "Enter") {
                      event.preventDefault();
                      rename(template, event.currentTarget.value);
                    } else if (event.key === "Escape") {
                      event.preventDefault();
                      event.currentTarget.value = template.name;
                    }
                  }}
                  onBlur={(event) => {
                    rename(template, event.currentTarget.value);
                  }}
                />
                <button
                  type="button"
                  className="icon-button"
                  aria-label={t("templates.delete", { name: template.name })}
                  title={t("templates.delete", { name: template.name })}
                  onClick={() => {
                    remove(template);
                  }}
                >
                  <TrashIcon />
                </button>
              </li>
            ))}
          </ul>
        )}
        <p className="field-hint templates-placeholders">{t("templates.placeholdersHint")}</p>
        {deleted !== null && (
          <p className="templates-deleted" role="status">
            {t("templates.deleted", { name: deleted.name })}{" "}
            <button type="button" className="secondary-button" onClick={undo}>
              {t("notes.undo")}
            </button>
          </p>
        )}
        {failed !== null && <p className="notes-message error-text">{t(failed)}</p>}
      </fieldset>
    </>
  );
}
