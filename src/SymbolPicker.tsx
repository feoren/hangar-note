// The choice of a note's symbol (ADR 0079), the content of a menu: a row a theme, then "No
// symbol". The arrows move through the grid, Home and End to its ends; Escape and Tab stay the
// menu's (PopupMenu.tsx).

import { useEffect, useRef } from "react";

import { useT } from "./i18n";
import { SymbolIcon } from "./symbolIcons";
import { SYMBOL_GROUPS, symbolName, symbolOf, symbolStep } from "./symbols";

export function SymbolPicker({
  chosen,
  onPick,
}: {
  chosen: string | undefined;
  onPick: (symbol: string | null) => void;
}) {
  const t = useT();
  const current = symbolOf(chosen);
  const grid = useRef<HTMLDivElement>(null);
  // The menu focuses its first entry; with a symbol chosen the arrows start at that one. A passive
  // effect, so it runs after the menu's own.
  useEffect(() => {
    grid.current?.querySelector<HTMLElement>("[data-symbol][aria-checked='true']")?.focus();
  }, []);
  return (
    <div
      ref={grid}
      className="symbol-picker"
      onKeyDown={(event) => {
        const items = [...event.currentTarget.querySelectorAll<HTMLElement>("button")];
        const next = symbolStep(
          event.key,
          items.findIndex((item) => item === event.target),
          items.length,
        );
        if (next === null) return;
        event.preventDefault();
        event.stopPropagation();
        items[next]?.focus();
      }}
    >
      {SYMBOL_GROUPS.map((group) => (
        <div key={group.key} role="group" aria-label={t(group.title)}>
          <p className="menu-heading" aria-hidden="true">
            {t(group.title)}
          </p>
          <div className="symbol-row">
            {group.symbols.map((symbol) => (
              <button
                key={symbol}
                type="button"
                role="menuitemradio"
                aria-checked={symbol === current}
                className="symbol-choice"
                data-symbol={symbol}
                title={t(symbolName(symbol))}
                aria-label={t(symbolName(symbol))}
                onClick={() => {
                  onPick(symbol);
                }}
              >
                <SymbolIcon symbol={symbol} size={18} />
              </button>
            ))}
          </div>
        </div>
      ))}
      <button
        type="button"
        role="menuitemradio"
        aria-checked={current === null}
        className="menu-item symbol-none"
        onClick={() => {
          onPick(null);
        }}
      >
        {t("symbol.none")}
      </button>
    </div>
  );
}
