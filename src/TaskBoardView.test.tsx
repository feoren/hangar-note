// @vitest-environment happy-dom
import { act, useEffect, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { createTranslator } from "./i18n";
import { TaskBoard, type TypedCards } from "./TaskBoardView";

const onChange = vi.fn<(text: string, next: string) => boolean>();
const onHistory = vi.fn();
/** Changes the note from outside the board. */
let outside: (text: string) => void;
let root: Root;
let parent: HTMLDivElement;

const typedRef: { current: TypedCards | null } = { current: null };

function Probe({ start, active }: { start: string; active?: boolean }) {
  const [text, setText] = useState(start);
  useEffect(() => {
    outside = setText;
  }, []);
  return (
    <TaskBoard
      t={createTranslator("en")}
      platform="windows"
      text={text}
      writable
      due={(date) => date}
      onChange={(before, next) => {
        // As the editor does: nothing is written over another text than the one changed.
        const applied = before === text && onChange(before, next);
        if (applied) setText(next);
        return applied;
      }}
      onRepeated={() => undefined}
      onHistory={onHistory}
      onClose={() => undefined}
      typedRef={typedRef}
      {...(active === undefined ? {} : { active })}
    />
  );
}

async function run(work: () => void) {
  await act(async () => {
    work();
    await Promise.resolve();
  });
}

const key = (target: Element | null, name: string, extra: KeyboardEventInit = {}) =>
  run(() => {
    target?.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true, ...extra }),
    );
  });

const card = () => parent.querySelector<HTMLElement>("[data-line='0']");
const column = () => card()?.closest("[data-column]")?.getAttribute("data-column");

beforeEach(async () => {
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  onChange.mockReset().mockReturnValue(true);
  onHistory.mockReset();
  parent = document.createElement("div");
  document.body.append(parent);
  root = createRoot(parent);
  await run(() => {
    root.render(<Probe start={"- [ ] pack\n- [ ] go"} />);
  });
});

afterEach(async () => {
  await run(() => {
    root.unmount();
  });
  parent.remove();
});

describe("the task board", () => {
  it("carries a card with Space, the arrows and Enter, and keeps the focus on it", async () => {
    await key(card(), " ");
    await key(card(), "ArrowRight");
    expect(onChange).not.toHaveBeenCalled();
    await key(card(), "Enter");
    expect(onChange).toHaveBeenCalledWith("- [ ] pack\n- [ ] go", "- [ ] pack #doing\n- [ ] go");
    expect(column()).toBe("doing");
    expect(document.activeElement).toBe(card());
    expect(parent.querySelector("[role=status]")?.textContent).toContain("In progress");
  });

  it("leaves the card where it was on Escape and past the last column", async () => {
    await key(card(), " ");
    await key(card(), "ArrowLeft");
    await key(card(), "ArrowRight");
    await key(card(), "Escape");
    expect(onChange).not.toHaveBeenCalled();
    expect(column()).toBe("open");
  });

  it("adds a card from the column and edits one in place", async () => {
    const add = parent.querySelector<HTMLButtonElement>("[data-column=done] .board-add");
    await run(() => add?.click());
    const field = parent.querySelector<HTMLInputElement>(".board-field");
    if (field) field.value = "visa";
    await key(field, "Enter");
    expect(onChange).toHaveBeenLastCalledWith(
      "- [ ] pack\n- [ ] go",
      "- [ ] pack\n- [ ] go\n- [x] visa",
    );
    await run(() => card()?.click());
    const edit = parent.querySelector<HTMLInputElement>(".board-card .board-field");
    if (edit) edit.value = "pack bags";
    await key(edit, "Enter");
    expect(onChange.mock.lastCall?.[1]).toContain("- [ ] pack bags\n");
  });

  it("hands undo to the editor", async () => {
    await key(card(), "z", { ctrlKey: true });
    expect(onHistory).toHaveBeenCalledWith("undo");
  });
});

const START = "x\n- [ ] A\n- [ ] B\n- [ ] C";
const CHANGED = `from outside\n${START}`;
const main = (words: string) =>
  Array.from(parent.querySelectorAll<HTMLElement>(".board-card-main")).find(
    (each) => each.textContent === words,
  ) ?? null;
const field = () => parent.querySelector<HTMLInputElement>(".board-field");

describe("the task board when the note is changed from outside", () => {
  beforeEach(async () => {
    await run(() => {
      outside(START);
    });
  });

  it("keeps the typed words and writes nothing on the first Enter", async () => {
    await run(() => main("B")?.click());
    const edit = field();
    if (edit) edit.value = "B new";
    await run(() => edit?.dispatchEvent(new Event("input", { bubbles: true })));
    await run(() => {
      outside(CHANGED);
    });
    expect(field()?.value).toBe("B new");
    await key(field(), "Enter");
    expect(onChange).not.toHaveBeenCalled();
    expect(field()?.value).toBe("B new");
    // Asked again, it goes into the card it was typed for.
    await key(field(), "Enter");
    expect(onChange.mock.lastCall?.[1]).toBe("from outside\nx\n- [ ] A\n- [ ] B new\n- [ ] C");
  });

  it("offers typed words as a new card once their card is gone", async () => {
    await run(() => main("B")?.click());
    const edit = field();
    if (edit) edit.value = "B new";
    await run(() => edit?.dispatchEvent(new Event("input", { bubbles: true })));
    await run(() => {
      outside("x\n- [ ] A\n- [ ] C");
    });
    await key(field(), "Enter");
    expect(onChange).not.toHaveBeenCalled();
    expect(field()?.value).toBe("B new");
  });

  const typed = async (words: string) => {
    const open = field();
    if (open) open.value = words;
    await run(() => open?.dispatchEvent(new Event("input", { bubbles: true })));
  };
  /** As a browser does it: the focus moves first, then comes the click. */
  const leaveFor = async (target: () => HTMLElement | null) => {
    await run(() => target()?.focus());
    await run(() => target()?.click());
  };

  it("writes the words into their card when another one is clicked", async () => {
    await run(() => main("B")?.click());
    await typed("B new");
    await run(() => {
      outside(CHANGED);
    });
    await leaveFor(() => main("C"));
    expect(onChange.mock.lastCall?.[1]).toBe("from outside\nx\n- [ ] A\n- [ ] B new\n- [ ] C");
    expect(field()?.value).toBe("C");
  });

  it("keeps a new card's words when another card is clicked", async () => {
    await run(() => parent.querySelector<HTMLElement>(".board-add")?.click());
    await typed("D");
    await run(() => {
      outside(CHANGED);
    });
    await leaveFor(() => main("C"));
    expect(onChange.mock.lastCall?.[1]).toBe(`${CHANGED}\n- [ ] D`);
  });

  it("goes back to refused words before another card opens", async () => {
    await run(() => main("B")?.click());
    await typed("B new");
    onChange.mockReturnValue(false);
    await leaveFor(() => main("C"));
    expect(field()?.value).toBe("B new");
    expect(document.activeElement).toBe(field());
  });

  it("shows the field also when its line holds no card any more", async () => {
    await run(() => main("C")?.click());
    await typed("C new");
    await run(() => {
      outside("x\n- [ ] A\n- [ ] B\none\ntwo\n- [ ] C");
    });
    expect(field()?.value).toBe("C new");
  });

  it("changes neither of two cards alike and keeps the words as a new one", async () => {
    const twins = "- [ ] T\n  - [ ] one\n- [ ] T\n  - [ ] two";
    await run(() => {
      outside(twins);
    });
    await run(() => parent.querySelector<HTMLElement>("[data-line='2']")?.click());
    await typed("T new");
    await run(() => {
      outside(`y\n${twins}`);
    });
    await leaveFor(() => main("T"));
    expect(onChange.mock.lastCall?.[1]).toBe(`y\n${twins}\n- [ ] T new`);
  });

  it("brings no deleted card back that was only opened", async () => {
    await run(() => main("B")?.click());
    await run(() => {
      outside("x\n- [ ] A\n- [ ] C");
    });
    await leaveFor(() => main("C"));
    expect(onChange).not.toHaveBeenCalled();
  });

  it("drops no carried card", async () => {
    await key(main("B"), " ");
    await key(main("B"), "ArrowRight");
    await run(() => {
      outside(CHANGED);
    });
    await key(document.body, "Enter");
    expect(onChange).not.toHaveBeenCalled();
    expect(main("A")?.closest("[data-column]")?.getAttribute("data-column")).toBe("open");
  });

  it("drops no dragged card", async () => {
    const target = parent.querySelector("[data-column=done]");
    vi.spyOn(document, "elementFromPoint").mockReturnValue(target);
    const pointer = (on: EventTarget | null, type: string, x: number) =>
      run(() => {
        on?.dispatchEvent(
          new PointerEvent(type, { bubbles: true, button: 0, clientX: x, clientY: 5 }),
        );
      });
    await pointer(main("B"), "pointerdown", 0);
    await pointer(window, "pointermove", 200);
    await run(() => {
      outside(CHANGED);
    });
    await pointer(window, "pointerup", 200);
    expect(onChange).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });

  it("leaves a finger to scroll the board", async () => {
    vi.spyOn(document, "elementFromPoint").mockReturnValue(
      parent.querySelector("[data-column=done]"),
    );
    const touch = (on: EventTarget | null, type: string, x: number) =>
      run(() => {
        on?.dispatchEvent(
          new PointerEvent(type, {
            bubbles: true,
            button: 0,
            clientX: x,
            clientY: 5,
            pointerType: "touch",
          }),
        );
      });
    await touch(main("B"), "pointerdown", 0);
    await touch(window, "pointermove", 200);
    await touch(window, "pointerup", 200);
    expect(onChange).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });
});

describe("the field of a new card", () => {
  it("gives the focus back to its button on Escape", async () => {
    const add = () => parent.querySelector<HTMLButtonElement>("[data-column=doing] .board-add");
    await run(() => add()?.click());
    await key(field(), "Escape");
    expect(document.activeElement).toBe(add());
  });
});

describe("beside other notes (ADR 0071)", () => {
  const type = async (value: string) => {
    await run(() => {
      parent.querySelector<HTMLElement>(".board-add")?.click();
    });
    await run(() => {
      const field = parent.querySelector<HTMLInputElement>(".board-field");
      if (field === null) throw new Error("no field");
      field.value = value;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    });
  };
  const words = "- [ ] pack\n- [ ] go\n- [ ] eat";

  it("hands typed words over once, into the text as it is by then", async () => {
    await type("eat");
    expect(typedRef.current?.waiting()).toBe(true);
    await run(() => {
      expect(typedRef.current?.take("- [ ] pack\n- [ ] go")).toBe(true);
      expect(typedRef.current?.take("- [ ] pack\n- [ ] go")).toBe(true);
    });
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("- [ ] pack\n- [ ] go", words);
    expect(typedRef.current?.waiting()).toBe(false);
  });

  it("keeps words that are refused, and lets them go only when told to", async () => {
    onChange.mockReturnValue(false);
    await type("eat");
    await run(() => {
      expect(typedRef.current?.take("- [ ] pack\n- [ ] go")).toBe(false);
    });
    expect(typedRef.current?.waiting()).toBe(true);
    await run(() => {
      typedRef.current?.drop();
    });
    expect(typedRef.current?.waiting()).toBe(false);
  });

  it("writes them when the board is taken away", async () => {
    await type("eat");
    await run(() => {
      root.render(null);
    });
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("- [ ] pack\n- [ ] go", words);
    expect(typedRef.current).toBeNull();
  });

  it("takes the focus only in the note in use", async () => {
    await run(() => {
      root.render(<Probe key="other" start="- [ ] pack" active={false} />);
    });
    expect(parent.contains(document.activeElement)).toBe(false);
  });

  it("lets a carried card go once the keys go to another pane", async () => {
    const other = document.body.appendChild(document.createElement("div"));
    other.className = "note-pane";
    const button = other.appendChild(document.createElement("button"));
    await key(card(), " ");
    await run(() => {
      button.focus();
    });
    await key(button, "ArrowRight");
    await key(button, "Enter");
    other.remove();
    expect(onChange).not.toHaveBeenCalled();
    expect(column()).toBe("open");
  });
});
