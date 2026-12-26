// @vitest-environment happy-dom
import { redo, undo } from "@codemirror/commands";
import { EditorSelection } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";

import { createNoteEditor, type NoteEditor } from "./editor";
import { setChatPreview } from "./editorChat";
import { tableAction, tableAt } from "./editorTables";

let opened: { editor: NoteEditor; parent: HTMLElement }[] = [];

afterEach(() => {
  for (const { editor, parent } of opened) {
    editor.destroy();
    parent.remove();
  }
  opened = [];
});

/** An editor whose text holds `|cursor|` where `^` stands in `marked`. */
function open(marked: string, readOnly = false) {
  const parent = document.createElement("div");
  document.body.append(parent);
  const at = marked.indexOf("^");
  const editor = createNoteEditor(parent, {
    text: marked.replace("^", ""),
    label: "Note",
    placeholder: "Write",
    taskLabel: "Task",
    onChange: () => undefined,
    onFocus: () => undefined,
    readOnly,
  });
  opened.push({ editor, parent });
  const content = parent.querySelector<HTMLElement>(".cm-content");
  const view = content === null ? null : EditorView.findFromDOM(content);
  if (content === null || view === null) throw new Error("no editor");
  if (at >= 0) view.dispatch({ selection: EditorSelection.cursor(at) });
  const press = (key: string, more: KeyboardEventInit = {}) => {
    const code = { Tab: 9, Enter: 13, Escape: 27 }[key] ?? 0;
    const event = new KeyboardEvent("keydown", {
      key,
      // CodeMirror reads `keyCode` for its way out with Escape and Tab.
      // eslint-disable-next-line @typescript-eslint/no-deprecated
      keyCode: code,
      bubbles: true,
      cancelable: true,
      ...more,
    });
    content.dispatchEvent(event);
    return event.defaultPrevented;
  };
  /** The text with `^` at the cursor. */
  const shown = () => {
    const text = view.state.doc.toString();
    const head = view.state.selection.main.head;
    return `${text.slice(0, head)}^${text.slice(head)}`;
  };
  return { editor, view, content, parent, press, shown };
}

const TABLE = "| a   | b   |\n| --- | --- |\n| 1   | 2   |";

describe("Tab in a table", () => {
  it("goes to the next cell and back, aligning as it goes", () => {
    const { press, shown } = open("|a^|b|\n|-|-|\n|1|2|");
    expect(press("Tab")).toBe(true);
    expect(shown()).toBe("| a   | b^   |\n| --- | --- |\n| 1   | 2   |");
    press("Tab");
    expect(shown()).toBe("| a   | b   |\n| --- | --- |\n| 1^   | 2   |");
    press("Tab", { shiftKey: true });
    expect(shown()).toBe("| a   | b^   |\n| --- | --- |\n| 1   | 2   |");
  });

  it("adds a row in the last cell, and one undo takes exactly that back", () => {
    const { press, view, shown } = open("| a   | b   |\n| --- | --- |\n| 1   | 2^   |");
    press("Tab");
    expect(shown()).toBe(`${TABLE}\n| ^    |     |`);
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(TABLE);
    expect(redo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(`${TABLE}\n|     |     |`);
  });

  it("leaves Shift+Tab in the first cell to the window", () => {
    const { press, view } = open("| a^ |\n| --- |");
    expect(press("Tab", { shiftKey: true })).toBe(false);
    expect(view.state.doc.toString()).toBe("| a |\n| --- |");
  });

  it("can be left with Escape, then Tab moves the focus", () => {
    const { press, view } = open(`| a^ |\n| --- |`);
    press("Escape");
    expect(press("Tab")).toBe(false);
    expect(view.state.doc.toString()).toBe("| a |\n| --- |");
  });

  it.each([
    ["outside a table", "plain^ text"],
    ["in a code block", "```\n|a^|b|\n|-|-|\n```"],
    ["in a quote", "> |a^|b|\n> |-|-|"],
    ["on a line without bars under a table", "|a|\n|-|\nte^xt"],
  ])("does what it did before %s", (_where, text) => {
    const { press, view } = open(text);
    expect(press("Tab")).toBe(false);
    expect(view.state.doc.toString()).toBe(text.replace("^", ""));
  });

  it("still indents a list item that holds a bar", () => {
    const { press, view } = open("- a | b^");
    expect(press("Tab")).toBe(true);
    expect(view.state.doc.toString()).toBe("  - a | b");
  });

  it("changes nothing in a note that cannot be written", () => {
    const { press, view } = open("|a^|b|\n|-|-|", true);
    press("Tab");
    press("Enter");
    expect(view.state.doc.toString()).toBe("|a|b|\n|-|-|");
  });
});

describe("Enter in a table", () => {
  it("goes to the cell below", () => {
    const { press, shown } = open("| a   | b^   |\n| --- | --- |\n| 1   | 2   |");
    press("Enter");
    expect(shown()).toBe("| a   | b   |\n| --- | --- |\n| 1   | 2^   |");
  });

  it("adds a row under the last one", () => {
    const { press, shown } = open("| a |\n| --- |\n| 1^ |");
    press("Enter");
    expect(shown()).toBe("| a   |\n| --- |\n| 1   |\n| ^    |");
  });

  it("leaves the table on an empty last row, after a blank line", () => {
    const { press, shown, view } = open("| a |\n| --- |\n| 1 |\n| ^  |\nbelow");
    press("Enter");
    expect(shown()).toBe("| a   |\n| --- |\n| 1   |\n\n^\n\nbelow");
    undo(view);
    expect(view.state.doc.toString()).toBe("| a |\n| --- |\n| 1 |\n|   |\nbelow");
  });

  it("is the usual new line behind the last line and before the first bar", () => {
    const end = open("| a |\n| --- |\n| 1 |^");
    end.press("Enter");
    expect(end.shown()).toBe("| a |\n| --- |\n| 1 |\n^");
    const start = open("^| a |\n| --- |");
    start.press("Enter");
    expect(start.view.state.doc.toString()).toBe("\n| a |\n| --- |");
  });
});

describe("rows and columns", () => {
  const start = "| a   | b   |\n| --- | --- |\n| 1^   | 2   |\n| 3   | 4   |";

  it.each([
    ["rowAdd", "| a   | b   |\n| --- | --- |\n| 1   | 2   |\n| ^    |     |\n| 3   | 4   |"],
    ["rowDelete", "| a   | b   |\n| --- | --- |\n| 3^   | 4   |"],
    [
      "columnAdd",
      "| a   |     | b   |\n| --- | --- | --- |\n| 1   | ^    | 2   |\n| 3   |     | 4   |",
    ],
    ["columnDelete", "| b   |\n| --- |\n| 2^   |\n| 4   |"],
  ] as const)("%s is one step", (action, expected) => {
    const { view, shown } = open(start);
    tableAction(view, action);
    expect(shown()).toBe(expected);
    expect(undo(view)).toBe(true);
    expect(view.state.doc.toString()).toBe(start.replace("^", ""));
  });

  it("keeps the header", () => {
    const { view } = open("| a^ |\n| --- |");
    tableAction(view, "rowDelete");
    tableAction(view, "columnDelete");
    expect(view.state.doc.toString()).toBe("| a |\n| --- |");
  });
});

describe("a change from outside", () => {
  it("is never undone by a step of the table", () => {
    const { editor, view, press } = open("intro\n\n|a^|b|\n|-|-|\n|1|2|");
    press("Tab");
    const elsewhere = `${view.state.doc.toString().replace("| 1   | 2   |", "| one | two |")}\n\nmore`;
    editor.update(elsewhere);
    expect(view.state.doc.toString()).toBe(elsewhere);
    expect(undo(view)).toBe(false);
    press("Tab");
    expect(view.state.doc.toString()).toContain("| one | two |");
    expect(view.state.doc.toString()).toContain("more");
  });
});

describe("the look and the bar", () => {
  it("draws rows and cells, not in code, and keeps every character", () => {
    const { parent } = open("|a|b|\n|-|--:|\n|1|2|\n\n```\n| b |\n| --- |\n```");
    expect(parent.querySelectorAll(".cm-table-line")).toHaveLength(3);
    expect(parent.querySelectorAll(".cm-table-cell")).toHaveLength(6);
    expect(parent.querySelectorAll(".cm-table-right")).toHaveLength(2);
    expect(parent.querySelector(".cm-table-head")?.textContent).toBe("|a|b|");
    expect(parent.querySelector(".cm-table-block")).not.toBeNull();
  });

  /**
   * The editor takes itself for focused. A real focus would move the DOM selection within an
   * update, which happy-dom reports at once and no browser does.
   */
  function focused(marked: string) {
    const made = open(marked);
    vi.spyOn(made.view, "hasFocus", "get").mockReturnValue(true);
    made.view.dispatch({ selection: made.view.state.selection });
    return made;
  }

  it("folds the delimiter row until the cursor stands in it", () => {
    expect(focused("|a^|\n|---|\n|1|").parent.querySelector(".cm-table-folded")).not.toBeNull();
    const inside = focused("|a|\n|-^--|\n|1|");
    expect(inside.parent.querySelector(".cm-table-folded")).toBeNull();
    expect(inside.parent.querySelector(".cm-table-delimiter")).not.toBeNull();
  });

  it("gives padding blanks no room, unless the cursor types in them", () => {
    const pads = (parent: HTMLElement) =>
      [...parent.querySelectorAll(".cm-table-head .cm-table-pad")].map((each) => each.textContent);
    expect(pads(open("| a      |\n| --- |").parent)).toEqual([" ", "      "]);
    expect(pads(focused("| a   ^   |\n| --- |").parent)).toEqual([" "]);
  });

  it("hides the backslash before a bar in a cell until the cursor stands at it", () => {
    const pads = (parent: HTMLElement) =>
      [...parent.querySelectorAll(".cm-table-pad")].map((each) => each.textContent);
    expect(pads(open("| a \\| b |\n|---|").parent)).toContain("\\");
    expect(pads(focused("| a \\^| b |\n|---|").parent)).not.toContain("\\");
  });

  it("keeps the cursor in the clicked cell", () => {
    const { view, parent } = open("| a | b |\n|---|---|");
    const cell = parent.querySelectorAll(".cm-table-cell")[0];
    const click = (from: number) => {
      view.dispatch({ selection: EditorSelection.cursor(from) });
      cell?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
      return view.state.selection.main.head;
    };
    // Behind the closing bar and in front of the opening one.
    expect(click(5)).toBe(4);
    expect(click(0)).toBe(1);
    expect(click(3)).toBe(3);
  });

  it("shows the bar in a focused table and reaches it with Alt+F10", async () => {
    const { view, press, parent } = open("| a^ |\n| --- |\n\ntext");
    view.focus();
    view.dispatch({ selection: view.state.selection });
    const bar = parent.querySelector<HTMLElement>(".cm-table-bar");
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(bar?.getAttribute("role")).toBe("toolbar");
    expect(press("F10", { altKey: true })).toBe(true);
    const first = document.activeElement;
    expect(first?.getAttribute("data-action")).toBe("rowAdd");
    first?.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    // Deleting the header row is not offered, so the arrow steps over it.
    expect(document.activeElement?.getAttribute("data-action")).toBe("columnAdd");
    expect(editorCloses()).toBe(true);
    expect(view.hasFocus).toBe(true);

    function editorCloses() {
      return opened[0]?.editor.closeFormatBar() ?? false;
    }
  });

  it("finds no table for a selection over two rows", () => {
    const { view } = open(TABLE);
    view.dispatch({ selection: EditorSelection.range(2, TABLE.length - 2) });
    expect(tableAt(view.state)).toBeNull();
  });

  it("hides the marks of bold text in a table as elsewhere", () => {
    const { content } = open("| **a** |\n| --- |\n\ntext");
    expect(content.textContent).not.toContain("**a**");
  });
});

describe("putting a table in", () => {
  it("goes below the text of the line, with the cursor in the first header cell", () => {
    const { editor, view, shown } = open("intro^\nafter");
    editor.format("table");
    const rows =
      "|     |     |     |\n| --- | --- | --- |\n|     |     |     |\n|     |     |     |";
    expect(shown()).toBe(`intro\n\n| ^${rows.slice(2)}\n\nafter`);
    // happy-dom reports a moved selection at once, within the update, which no browser does.
    view.contentDOM.blur();
    undo(view);
    expect(view.state.doc.toString()).toBe("intro\nafter");
  });

  it("goes neither into a table nor into code", () => {
    for (const text of ["| a^ |\n| --- |", "```\n^x\n```"]) {
      const { editor, view } = open(text);
      editor.format("table");
      expect(view.state.doc.toString()).toBe(text.replace("^", ""));
    }
  });
});

describe("several lines into a table", () => {
  const paste = (content: HTMLElement, text: string) => {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    content.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  };

  it("become one line in a cell, pasted or dictated, in one step of undo", () => {
    for (const write of ["paste", "dictate"] as const) {
      const { editor, view, content, shown } = open("| a^ |\n| --- |\n| 1 |");
      if (write === "paste") paste(content, "x\r\ny\n\nz");
      else editor.dictate("x\ny\n\nz");
      expect(shown()).toMatch(/^\| a ?x y z\^ \|\n\| --- \|\n\| 1 \|$/);
      undo(view);
      expect(view.state.doc.toString()).toBe("| a |\n| --- |\n| 1 |");
    }
  });

  it("stay lines behind the last bar of the last row, and outside a table", () => {
    const row = open("| a |\n| --- |\n| 1 |^");
    paste(row.content, "\n| 2 |\n| 3 |");
    expect(row.shown()).toBe("| a |\n| --- |\n| 1 |\n| 2 |\n| 3 |^");
    const dictated = open("| a |\n| --- |\n| 1 |^");
    dictated.editor.dictate("| 2 |\n| 3 |");
    expect(dictated.view.state.doc.lines).toBe(4);
    const text = open("see ^");
    paste(text.content, "x\ny");
    expect(text.shown()).toBe("see x\ny^");
  });

  it("go into a row above the header as they are", () => {
    const { content, shown } = open("^| a |\n| --- |");
    paste(content, "title\n\n");
    expect(shown()).toBe("title\n\n^| a |\n| --- |");
  });
});

describe("a bar behind backslashes", () => {
  it("is never hidden as padding", () => {
    const { parent } = open("|a\\\\|\n|-|\n|b|");
    const pads = [...parent.querySelectorAll(".cm-table-pad")].map((each) => each.textContent);
    expect(pads.filter((text) => text.includes("|"))).toEqual([]);
  });
});

describe("the bar and a change from outside", () => {
  it("measures nothing behind the end of a note that got shorter", () => {
    const { editor, view } = open(`${"text\n".repeat(20)}${TABLE.replace("1", "1^")}`);
    vi.spyOn(view, "hasFocus", "get").mockReturnValue(true);
    const reads: (() => unknown)[] = [];
    vi.spyOn(view, "requestMeasure").mockImplementation((request) => {
      if (request !== undefined) reads.push(() => request.read(view));
    });
    view.dispatch({ selection: view.state.selection });
    expect(reads.length).toBeGreaterThan(0);
    editor.update("x");
    expect(() => {
      for (const read of reads) read();
    }).not.toThrow();
  });
});

describe("a proposal of the AI over a table", () => {
  const BASE = "| a |\n| --- |\n| 1 |\n| 2 |";

  function propose(next: string) {
    const made = open(BASE);
    const labels = { removed: "Removed", added: "Added" };
    made.view.dispatch({ effects: setChatPreview.of({ base: BASE, next, done: true, labels }) });
    return made;
  }

  it("speaks a struck row from inside its first cell, not from a column of its own", () => {
    const { parent } = propose("| a |\n| --- |\n| 1 |\ntext");
    const spoken = parent.querySelector(".cm-table-line .sr-only");
    expect(spoken?.textContent).toBe("Removed: ");
    expect(spoken?.closest(".cm-table-cell")).not.toBeNull();
  });

  /** The rows as drawn, from the top: the cells of each, `-` before a struck one, `+` a new one. */
  const drawn = (content: HTMLElement) =>
    [...(content.querySelector(".cm-table-block")?.children ?? [])]
      .filter((row) => !row.classList.contains("cm-table-folded"))
      .map((row) => {
        const cells = [...row.querySelectorAll(".cm-table-cell")].map((cell) =>
          cell.textContent.replace(/Removed: |Added: |[|]/g, "").trim(),
        );
        const mark = row.classList.contains("cm-ai-removed")
          ? "-"
          : row.classList.contains("cm-ai-row")
            ? "+"
            : "";
        return mark + cells.join(",");
      });

  it.each([
    ["a row put in", "| a |\n| --- |\n| 1 |\n| new |\n| 2 |", ["a", "1", "+new", "2"]],
    ["two changed rows", "| a |\n| --- |\n| one |\n| two |", ["a", "-1", "-2", "+one", "+two"]],
    ["a changed row in the middle", "| a |\n| --- |\n| one |\n| 2 |", ["a", "-1", "+one", "2"]],
    ["a row added at the end", "| a |\n| --- |\n| 1 |\n| 2 |\n| 3 |", ["a", "1", "2", "+3"]],
  ])("shows %s where it goes, in the columns of the table", (_, next, rows) => {
    const { content } = propose(next);
    expect(drawn(content)).toEqual(rows);
    const spoken = content.querySelector(".cm-ai-row .sr-only");
    expect(spoken?.textContent).toBe("Added: ");
    expect(spoken?.closest(".cm-table-cell")).not.toBeNull();
  });

  it("shows a new line that is no row where it goes too", () => {
    const { content } = propose("| a |\n| --- |\n| 1 |\ntext\n| 2 |");
    const children = [...(content.querySelector(".cm-table-block")?.children ?? [])];
    expect(children.map((each) => each.classList.contains("cm-ai-added"))).toEqual([
      false,
      false,
      false,
      true,
      false,
    ]);
  });
});

describe("breaks that add rows", () => {
  const paste = (content: HTMLElement, text: string) => {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    content.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  };

  it("stay behind the last bar of any row", () => {
    const { content, view } = open("| a | b |\n|---|---|\n| 1 | 2 |^\n| 3 | 4 |");
    paste(content, "\n| x | y |\n| z | w |");
    expect(view.state.doc.toString()).toBe(
      "| a | b |\n|---|---|\n| 1 | 2 |\n| x | y |\n| z | w |\n| 3 | 4 |",
    );
  });

  it("stay at the very start of a row without an opening bar", () => {
    const { content, view } = open("a | b\n---|---\n^1 | 2");
    paste(content, "x | y\n");
    expect(view.state.doc.toString()).toBe("a | b\n---|---\nx | y\n1 | 2");
  });
});

describe("a bar put into a cell", () => {
  const paste = (content: HTMLElement, text: string) => {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    content.dispatchEvent(
      new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
    );
  };
  const CELL = "| ^ |\n|---|";

  it.each([
    ["paste", "du | sort", "du \\| sort"],
    ["paste", "du \\| sort|", "du \\| sort\\|"],
    ["paste", "a|\nb", "a\\| b"],
    ["drop", "a|b", "a\\|b"],
    ["dictate", "a | b", "a \\| b"],
  ])("by %s of %j is kept as text", (way, text, written) => {
    const { editor, view, content } = open(CELL);
    if (way === "paste") paste(content, text);
    else if (way === "dictate") editor.dictate(text);
    else {
      const head = view.state.selection.main.head;
      view.dispatch({ changes: { from: head, insert: text }, userEvent: "input.drop" });
    }
    expect(view.state.doc.line(1).text).toBe(`| ${written} |`);
  });

  it("stays a row when the text begins and ends with one", () => {
    const { content, view } = open(CELL);
    paste(content, "| x | y |");
    expect(view.state.doc.line(1).text).toBe("| | x | y | |");
  });

  it("splits when typed", () => {
    const { view } = open(CELL);
    view.dispatch({ changes: { from: 2, insert: "a|b" }, userEvent: "input.type" });
    expect(view.state.doc.line(1).text).toBe("| a|b |");
  });
});
