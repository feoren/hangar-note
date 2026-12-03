// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from "vitest";

import shared from "../tools/third_party_notices_anchors.json";
import {
  anchor,
  followReference,
  headingsByAnchor,
  inDocumentAnchor,
  linkAnchors,
  loadLicenses,
} from "./licenses";
import { renderMarkdown } from "./markdownPreview";

const renderer = () => Promise.resolve((text: string) => `<p>${text}</p>`);

describe("loadLicenses", () => {
  it("renders the text the backend reads", async () => {
    await expect(loadLicenses(() => Promise.resolve("MIT"), renderer)).resolves.toEqual({
      state: "shown",
      html: "<p>MIT</p>",
    });
  });

  it("fails when the file cannot be read", async () => {
    await expect(
      loadLicenses(() => Promise.reject(new Error("notices-unreadable")), renderer),
    ).resolves.toEqual({ state: "failed" });
  });

  it("fails when the renderer does not load or throws", async () => {
    const read = () => Promise.resolve("MIT");
    await expect(loadLicenses(read, () => Promise.reject(new Error("chunk")))).resolves.toEqual({
      state: "failed",
    });
    const throwing = () =>
      Promise.resolve((): string => {
        throw new Error("render");
      });
    await expect(loadLicenses(read, throwing)).resolves.toEqual({ state: "failed" });
  });
});

describe("anchor", () => {
  /** The generator writes the links with the same rule; both suites read these cases. */
  it.each(shared.cases)("gives $heading the anchor of the generator", (sample) => {
    expect(anchor(sample.heading)).toBe(sample.anchor);
  });

  it("checks enough shared cases to mean something", () => {
    expect(shared.cases.length).toBeGreaterThan(5);
  });
});

describe("inDocumentAnchor", () => {
  it("takes a place within the document, decoded", () => {
    expect(inDocumentAnchor("#mit-10")).toBe("mit-10");
    expect(inDocumentAnchor("#%C3%BCber-1")).toBe("über-1");
  });

  it("refuses every other address", () => {
    for (const href of [
      "",
      "#",
      "https://example.com/#mit-10",
      "mailto:someone@example.com",
      "THIRD_PARTY_NOTICES.md#mit-10",
      "/#mit-10",
      "#%E0%A4%A",
    ]) {
      expect(inDocumentAnchor(href)).toBeNull();
    }
  });
});

/** The notices as the dialog shows them: a reference, an outside link and the license texts. */
const NOTICES = [
  "# Third-party notices",
  "",
  "### serde 1.0.229",
  "",
  "- Source: <https://github.com/serde-rs/serde>",
  "- License text: [MIT 10](#mit-10)",
  "- Missing: [MIT 99](#mit-99)",
  "- Elsewhere: [MIT 10](https://example.com/#mit-10)",
  "",
  "## License texts",
  "",
  "### MIT 10",
  "",
  "Used by: serde 1.0.229",
].join("\n");

function rendered(): HTMLElement {
  const root = document.createElement("div");
  root.innerHTML = renderMarkdown(NOTICES, true);
  document.body.append(root);
  return root;
}

afterEach(() => {
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

describe("linkAnchors", () => {
  it("makes a reference to one of the text's headings a button with the link's text", () => {
    const root = rendered();
    expect(linkAnchors(root)).toBe(1);
    const buttons = root.querySelectorAll("button.licenses-jump");
    expect(buttons).toHaveLength(1);
    expect(buttons[0]?.textContent).toBe("MIT 10");
    expect(buttons[0]?.getAttribute("type")).toBe("button");
    expect(root.querySelector("a")).toBeNull();
  });

  it("leaves outside links and anchors without a heading as plain text", () => {
    const root = rendered();
    linkAnchors(root);
    const spans = [...root.querySelectorAll<HTMLElement>("span.md-link")].map((span) => span.title);
    expect(spans).toEqual([
      "https://github.com/serde-rs/serde",
      "#mit-99",
      "https://example.com/#mit-10",
    ]);
  });

  it("turns a reference with very many nodes into a button without hitting the argument limit", () => {
    const root = document.createElement("div");
    const heading = document.createElement("h3");
    heading.textContent = "MIT 1";
    const link = document.createElement("span");
    link.className = "md-link";
    link.title = "#mit-1";
    const many = 300_000;
    for (let index = 0; index < many; index += 1) link.append(document.createTextNode("x"));
    root.append(link, heading);
    expect(linkAnchors(root)).toBe(1);
    const button = root.querySelector("button.licenses-jump");
    expect(button?.textContent).toHaveLength(many);
    expect(root.querySelector("span.md-link")).toBeNull();
  });

  it("changes nothing when it runs again", () => {
    const root = rendered();
    linkAnchors(root);
    const once = root.innerHTML;
    expect(linkAnchors(root)).toBe(0);
    expect(root.innerHTML).toBe(once);
  });

  it("finds the headings by anchor, the first of two alike", () => {
    const root = document.createElement("div");
    root.innerHTML = "<h3>MIT 10</h3><h2>License texts</h2><h3>MIT 10</h3>";
    const found = headingsByAnchor(root);
    expect([...found.keys()]).toEqual(["mit-10", "license-texts"]);
    expect(found.get("mit-10")).toBe(root.firstElementChild);
  });
});

describe("followReference", () => {
  function jumpable() {
    const root = rendered();
    linkAnchors(root);
    const button = root.querySelector<HTMLElement>("button.licenses-jump");
    const heading = [...root.querySelectorAll<HTMLElement>("h3")].find(
      (h) => h.textContent === "MIT 10",
    );
    if (!button || !heading) throw new Error("notices not rendered");
    const scroll = vi.spyOn(heading, "scrollIntoView").mockImplementation(() => undefined);
    return { root, button, heading, scroll };
  }

  it("scrolls the heading to the top smoothly and focuses it", () => {
    const { root, button, heading, scroll } = jumpable();
    expect(followReference(root, button, false)).toBe(heading);
    expect(scroll).toHaveBeenCalledWith({ block: "start", behavior: "smooth" });
    expect(heading.tabIndex).toBe(-1);
    expect(document.activeElement).toBe(heading);
  });

  it("jumps without motion when the system asks for less", () => {
    const { root, button, scroll } = jumpable();
    followReference(root, button, true);
    expect(scroll).toHaveBeenCalledWith({ block: "start", behavior: "auto" });
  });

  it("follows a click on the text inside the button too", () => {
    const { root, button, heading } = jumpable();
    const inner = document.createElement("strong");
    inner.append(...button.childNodes);
    button.append(inner);
    expect(followReference(root, inner, false)).toBe(heading);
  });

  it("ignores clicks elsewhere and references outside the text", () => {
    const { root, scroll } = jumpable();
    expect(followReference(root, root.querySelector("h1"), false)).toBeNull();
    expect(followReference(root, null, false)).toBeNull();
    const stray = document.createElement("button");
    stray.className = "licenses-jump";
    stray.dataset["anchor"] = "mit-10";
    document.body.append(stray);
    expect(followReference(root, stray, false)).toBeNull();
    expect(scroll).not.toHaveBeenCalled();
    expect(window.location.hash).toBe("");
  });
});
