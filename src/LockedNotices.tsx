// What is out of the ordinary with the locked notes (ADR 0053), in one place above them: what
// happened, what waits, and one clear step for each. Without anything to say it is not there.

import { pluralKey, useT, type Language, type MessageKey } from "./i18n";
import { AlertIcon, CheckIcon } from "./icons";
import type { LockedTold } from "./lockedArea";
import {
  codeText,
  needsLook,
  type Line,
  type LockedNotice,
  type NoticeAction,
} from "./lockedTexts";

const LABELS: Readonly<Record<NoticeAction["is"], MessageKey>> = {
  newsRead: "locked.ok",
  resume: "locked.tryNow",
  giveUp: "locked.giveUp",
  openTrash: "locked.openTrash",
  discardRecords: "locked.discardRecords",
  bringBack: "locked.bringBack",
  lockAgain: "locked.lockAgain",
  leavePlain: "locked.leavePlain",
  reinstate: "locked.reinstate",
};

const TOLD: Readonly<Record<LockedTold, MessageKey>> = {
  helloAdded: "locked.helloAdded",
  helloRemoved: "locked.helloRemoved",
  copied: "locked.copied",
  savedAsCopy: "locked.savedAsCopy",
  noImages: "locked.noImages",
  restored: "locked.restored",
  setUpDone: "locked.setUpDone",
  gaveUpFormer: "locked.gaveUpFormer",
  gaveUpHere: "locked.gaveUpHere",
};

export function useLine(language: Language): (line: Line) => string {
  const t = useT();
  return (line) =>
    "plural" in line
      ? t(pluralKey(language, line.plural, line.count), { count: line.count })
      : t(line.key, { action: t("locked.allowWriting"), ...line.params });
}

interface ProblemProps {
  code: string | null;
  former?: boolean;
  otherwise?: MessageKey | null;
}

/**
 * What did not work, said at once; nothing for a code without a sentence. `former`: the place open
 * now is an earlier one, which "unconfirmed" then speaks of. `otherwise`: what a code without a
 * sentence of its own says here, where "Try again" would not help.
 */
export function LockedProblem({ code, former = false, otherwise = "error.failed" }: ProblemProps) {
  const t = useT();
  const known = code === null ? null : codeText(code, former);
  const key = known === "error.failed" ? otherwise : known;
  return (
    <div className="locked-problem" role="alert">
      {key !== null && <p>{t(key, { action: t("locked.allowWriting") })}</p>}
    </div>
  );
}

export function LockedToldLine({ told }: { told: LockedTold | null }) {
  const t = useT();
  return (
    <p className="locked-told" role="status">
      {told === null ? "" : t(TOLD[told])}
    </p>
  );
}

interface Props {
  notices: readonly LockedNotice[];
  language: Language;
  busy: boolean;
  /** Whether a step can be offered here (a folder this window does not know cannot be locked). */
  can: (action: NoticeAction) => boolean;
  onAction: (action: NoticeAction) => void;
}

export function LockedNotices({ notices, language, busy, can, onAction }: Props) {
  const t = useT();
  const say = useLine(language);
  if (notices.length === 0) return null;
  const look = needsLook(notices);
  return (
    <ul className="locked-notices" aria-label={t(look ? "locked.look" : "locked.title")}>
      {notices.map((notice) => {
        const reason = notice.reason === undefined ? null : codeText(notice.reason);
        const actions = notice.actions.filter(can);
        return (
          <li key={notice.key} className="locked-notice">
            {notice.done === true ? <CheckIcon size={16} /> : <AlertIcon size={16} />}
            <div className="locked-notice-text">
              {notice.lines.map((line, index) => (
                <p key={index}>{say(line)}</p>
              ))}
              {reason !== null && <p className="muted">{t(reason)}</p>}
              {actions.length > 0 && (
                <div className="locked-row">
                  {actions.map((action) => (
                    <button
                      key={action.is}
                      type="button"
                      className="secondary-button"
                      disabled={busy}
                      onClick={() => {
                        onAction(action);
                      }}
                    >
                      {t(LABELS[action.is])}
                    </button>
                  ))}
                </div>
              )}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
