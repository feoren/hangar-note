// "Desktop sets" (ADR 0048): the sticky notes on the desktop saved under a name, shown again with
// one click. A set is renamed in place; an update or a delete is taken back with "Undo" beside it.

import { useEffect, useRef, useState } from "react";

import {
  deleteDeskSet,
  listDeskSets,
  renameDeskSet,
  restoreDeskSet,
  saveDeskSet,
  switchDeskSet,
  updateDeskSet,
  type DeskSet,
} from "./api";
import { createDeleteGuard } from "./deleteGuard";
import { errorMessage } from "./errors";
import { useT, type MessageKey } from "./i18n";
import { CloseIcon, TrashIcon } from "./icons";
import { endsComposition } from "./shortcuts";

/** The longest name a set may have (`MAX_SET_NAME_CHARS` in sets.rs). */
const MAX_SET_NAME_LENGTH = 40;

interface Status {
  text: string;
  /** The set whose last change "Undo" takes back. */
  undo?: string;
  error?: boolean;
}

export function DeskSetsDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  const dialog = useRef<HTMLDialogElement>(null);
  const [sets, setSets] = useState<DeskSet[] | null>(null);
  const [name, setName] = useState("");
  const [status, setStatus] = useState<Status | null>(null);
  /** One action at a time: a switch waits for the sticky notes to save. */
  const [busy, setBusy] = useState(false);
  const [deletes] = useState(() => createDeleteGuard());
  const say = (key: MessageKey, params?: Record<string, string>, undo?: string) => {
    setStatus({ text: t(key, params), ...(undo === undefined ? {} : { undo }) });
  };
  const failed = (error: unknown) => {
    const message = errorMessage(error, "action");
    setStatus({ text: t(message?.key ?? "error.failed"), error: true });
  };

  useEffect(() => {
    const element = dialog.current;
    if (element === null) return;
    const before = document.activeElement;
    if (typeof element.showModal === "function" && !element.open) element.showModal();
    return () => {
      const back =
        before instanceof HTMLElement && before.isConnected && before !== document.body
          ? before
          : document.querySelector<HTMLElement>(".menu-button, [data-focus-id='nav']");
      back?.focus();
    };
  }, []);

  useEffect(() => {
    let live = true;
    listDeskSets()
      .then((value) => {
        if (live) setSets(value);
      })
      .catch(() => {
        if (live) setSets([]);
      });
    return () => {
      live = false;
    };
  }, []);

  /** Runs one action; `false` when it failed. */
  const run = async (action: () => Promise<unknown>): Promise<boolean> => {
    if (busy) return false;
    setBusy(true);
    setStatus(null);
    try {
      await action();
      return true;
    } catch (error: unknown) {
      failed(error);
      return false;
    } finally {
      setBusy(false);
    }
  };

  const save = () => {
    if (name.trim() === "") return;
    void run(async () => {
      setSets(await saveDeskSet(name.trim()));
      setName("");
    });
  };

  const show = (set: DeskSet) => {
    void run(async () => {
      const { shown, stayed, missing, failed } = await switchDeskSet(set.id);
      // Nothing of the set was there to show, so the desktop is as it was.
      if (shown === 0 && failed === 0) {
        say("sets.gone", { name: set.name });
        return;
      }
      const counted: [MessageKey, number][] = [
        ["sets.stayed", stayed],
        ["sets.missing", missing],
        ["sets.failed", failed],
      ];
      const problems = counted
        .filter(([, count]) => count > 0)
        .map(([key, count]) => t(key, { count: String(count) }));
      if (problems.length === 0) say("sets.shown", { name: set.name });
      else setStatus({ text: problems.join(" · ") });
    });
  };

  const update = (set: DeskSet) => {
    void run(async () => {
      setSets(await updateDeskSet(set.id));
      say("sets.updated", { name: set.name }, set.id);
    });
  };

  const remove = (set: DeskSet) => {
    if (!deletes.begin()) return;
    void run(async () => {
      setSets(await deleteDeskSet(set.id));
      say("sets.deleted", { name: set.name }, set.id);
    }).finally(deletes.end);
  };

  const undo = (id: string) => {
    void run(async () => {
      setSets(await restoreDeskSet(id));
    });
  };

  const rename = (set: DeskSet, field: HTMLInputElement) => {
    const next = field.value.trim();
    if (next === set.name) return;
    renameDeskSet(set.id, next)
      .then((value) => {
        // The field stays, so it takes the stored name itself.
        field.value = value.find((each) => each.id === set.id)?.name ?? next;
        setSets(value);
        setStatus(null);
      })
      .catch((error: unknown) => {
        field.value = set.name;
        failed(error);
      });
  };

  return (
    <dialog
      ref={dialog}
      className="keys-dialog sets-dialog"
      aria-labelledby="sets-title"
      onClose={onClose}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      // The browser would close the dialog on the Escape that ends a composition in a name.
      onKeyDown={(event) => {
        if (event.key === "Escape" && endsComposition(event.nativeEvent)) event.preventDefault();
      }}
    >
      <div className="keys-box">
        <header className="keys-head">
          <h2 id="sets-title">{t("sets.title")}</h2>
          <button
            type="button"
            className="icon-button"
            aria-label={t("notes.closeSheet")}
            title={t("notes.closeSheet")}
            onClick={onClose}
          >
            <CloseIcon />
          </button>
        </header>
        <p className="field-hint">{t("sets.intro")}</p>
        {sets !== null && sets.length === 0 && <p className="field-hint">{t("sets.none")}</p>}
        {sets !== null && sets.length > 0 && (
          <ul className="template-list sets-list">
            {sets.map((set) => (
              <li key={set.id} className="sets-row">
                <div className="template-row">
                  <input
                    aria-label={t("sets.nameOf", { name: set.name })}
                    defaultValue={set.name}
                    maxLength={MAX_SET_NAME_LENGTH}
                    onKeyDown={(event) => {
                      if (endsComposition(event.nativeEvent)) return;
                      if (event.key === "Enter") {
                        event.preventDefault();
                        rename(set, event.currentTarget);
                      }
                    }}
                    onBlur={(event) => {
                      rename(set, event.currentTarget);
                    }}
                  />
                  <button
                    type="button"
                    className="primary-button"
                    aria-label={t("sets.showOf", { name: set.name })}
                    disabled={busy}
                    onClick={() => {
                      show(set);
                    }}
                  >
                    {t("sets.show")}
                  </button>
                </div>
                <div className="sets-row-more">
                  <span className="field-hint">
                    {t("sets.count", { count: String(set.count) })}
                  </span>
                  <button
                    type="button"
                    className="secondary-button"
                    aria-label={t("sets.updateOf", { name: set.name })}
                    disabled={busy}
                    onClick={() => {
                      update(set);
                    }}
                  >
                    {t("sets.update")}
                  </button>
                  <button
                    type="button"
                    className="icon-button"
                    aria-label={t("sets.delete", { name: set.name })}
                    title={t("sets.delete", { name: set.name })}
                    disabled={busy}
                    onClick={() => {
                      remove(set);
                    }}
                  >
                    <TrashIcon />
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
        {status !== null && (
          <p
            className={status.error === true ? "templates-deleted error-text" : "templates-deleted"}
            role="status"
          >
            {status.text}{" "}
            {status.undo !== undefined && (
              <button
                type="button"
                className="secondary-button"
                onClick={() => {
                  undo(status.undo ?? "");
                }}
              >
                {t("notes.undo")}
              </button>
            )}
          </p>
        )}
        <form
          className="template-row sets-new"
          onSubmit={(event) => {
            event.preventDefault();
            save();
          }}
        >
          <input
            aria-label={t("sets.name")}
            placeholder={t("sets.name")}
            value={name}
            maxLength={MAX_SET_NAME_LENGTH}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
          <button type="submit" className="secondary-button" disabled={busy || name.trim() === ""}>
            {t("sets.save")}
          </button>
        </form>
      </div>
    </dialog>
  );
}
