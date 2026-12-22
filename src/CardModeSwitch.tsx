// The choice of how the paper look's cards behave when they are moved (ADR 0039): fixed, snapping to
// the grid or free. A radio group like the look switch (LookSwitch.tsx): one Tab stop, the arrow
// keys, Home and End move the choice. Words where the bar has room for them, else icons (styles.css).
// Away in a narrow room, where the cards stand in one column.

import { useRef } from "react";

import { CARD_MODES, type CardMode } from "./cardLayout";
import type { MessageKey } from "./i18n";
import { CardsFixedIcon, CardsFreeIcon, CardsSnapIcon } from "./icons";
import { radioTarget } from "./shortcuts";
import type { NotesModel } from "./useNotesArea";

interface Option {
  Icon: (props: { size?: number }) => React.ReactElement;
  name: MessageKey;
  hint: MessageKey;
}

const OPTIONS: Readonly<Record<CardMode, Option>> = {
  fixed: { Icon: CardsFixedIcon, name: "cards.fixed", hint: "cards.fixedHint" },
  snap: { Icon: CardsSnapIcon, name: "cards.snap", hint: "cards.snapHint" },
  free: { Icon: CardsFreeIcon, name: "cards.free", hint: "cards.freeHint" },
};

export function CardModeSwitch({ m }: { m: NotesModel }) {
  const { t, cards, cardMode } = m;
  const radios = useRef<(HTMLButtonElement | null)[]>([]);
  if (!cards.free) return null;
  const choose = (next: CardMode) => {
    if (next !== cardMode) m.chooseCardMode(next);
  };
  return (
    <div className="look-switch card-modes" role="radiogroup" aria-label={t("cards.mode")}>
      {CARD_MODES.map((mode, index) => {
        const { Icon, name, hint } = OPTIONS[mode];
        const chosen = mode === cardMode;
        return (
          <button
            key={mode}
            ref={(element) => {
              radios.current[index] = element;
            }}
            type="button"
            role="radio"
            className="look-option"
            data-card-mode={mode}
            aria-checked={chosen}
            aria-label={t(name)}
            title={`${t(name)}: ${t(hint)}`}
            tabIndex={chosen ? 0 : -1}
            onClick={() => {
              choose(mode);
            }}
            onKeyDown={(event) => {
              const rtl = document.documentElement.dir === "rtl";
              const target = radioTarget(event, index, CARD_MODES.length, rtl);
              const next = target === null ? undefined : CARD_MODES[target];
              if (target === null || next === undefined) return;
              event.preventDefault();
              radios.current[target]?.focus();
              choose(next);
            }}
          >
            <Icon size={16} />
            <span className="card-mode-name">{t(name)}</span>
          </button>
        );
      })}
    </div>
  );
}
