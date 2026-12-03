// "Third-party licenses" (ADR 0026): what the dialog shows while THIRD_PARTY_NOTICES.md loads,
// once it is rendered, or when it could not be read, and how its references to a license text
// lead there. Apart from the dialog, so it is tested without a window.

export type LicensesView =
  { state: "loading" } | { state: "shown"; html: string } | { state: "failed" };

/**
 * Reads the notices and renders them to HTML. `read` asks the backend for the text, `renderer`
 * loads the Markdown renderer; both run only now, so neither the text (about 400 KB) nor the
 * renderer is part of the notes area's start. Any failure of either is `failed`.
 */
export async function loadLicenses(
  read: () => Promise<string>,
  renderer: () => Promise<(text: string) => string>,
): Promise<LicensesView> {
  try {
    const [text, render] = await Promise.all([read(), renderer()]);
    return { state: "shown", html: render(text) };
  } catch {
    return { state: "failed" };
  }
}

// The references within the notices: each package names its license text below as a Markdown
// anchor (`[MIT 10](#mit-10)`). markdownPreview.ts renders every link as plain text, since a link
// would navigate the WebView; here only those anchors become buttons that scroll the text to their
// heading. Nothing navigates, `location.hash` stays as it is, and the headings get no `id`, so no
// heading can clash with an id of the app: a reference finds its heading by comparing anchors.

/** The class of a reference made into a button. */
const JUMP = "licenses-jump";
const HEADINGS = "h1, h2, h3, h4, h5, h6";
/** Python's `\w` (letters, digits, underscore, in any script), the hyphen and the space. */
const NOT_ANCHOR = /[^\p{L}\p{N}_\- ]/gu;

/**
 * The anchor of a heading as GitHub makes it: lower case, punctuation dropped, each space a
 * hyphen ("Apache-2.0 3" is "apache-20-3"). The same rule as `anchor()` in
 * tools/third_party_notices.py, which writes the links; tools/third_party_notices_anchors.json
 * holds the cases both test suites check.
 */
export function anchor(heading: string): string {
  return heading.trim().toLowerCase().replace(NOT_ANCHOR, "").replaceAll(" ", "-");
}

/**
 * The anchor a link points at when it is a place within the document (`#mit-10`), else `null`:
 * every address with a scheme or a path stays a link to nowhere.
 */
export function inDocumentAnchor(href: string): string | null {
  if (!href.startsWith("#") || href.length < 2) return null;
  try {
    // markdown-it percent-encodes the address; a heading's anchor is the decoded text.
    return decodeURIComponent(href.slice(1));
  } catch {
    return null;
  }
}

/** The headings under `root` by their anchor; of two with the same anchor the first counts. */
export function headingsByAnchor(root: ParentNode): Map<string, HTMLElement> {
  const found = new Map<string, HTMLElement>();
  for (const heading of root.querySelectorAll<HTMLElement>(HEADINGS)) {
    const key = anchor(heading.textContent);
    if (key !== "" && !found.has(key)) found.set(key, heading);
  }
  return found;
}

/**
 * Makes each reference under `root` to one of its own headings a button that keeps the link's
 * text; links elsewhere, and anchors without a heading, stay plain text. The button gets the
 * link's text as a text node, never parsed from a string. Running it again changes nothing.
 * Returns how many it made.
 */
export function linkAnchors(root: HTMLElement): number {
  const headings = headingsByAnchor(root);
  let made = 0;
  // markdownPreview.ts keeps a link's address in the span's tooltip.
  for (const link of root.querySelectorAll<HTMLElement>("span.md-link")) {
    const target = inDocumentAnchor(link.title);
    if (target === null || !headings.has(target)) continue;
    const button = root.ownerDocument.createElement("button");
    button.type = "button";
    button.className = JUMP;
    button.dataset["anchor"] = target;
    // The text alone, the generator's references are plain names ("MIT 10"). Moving the child
    // nodes instead fails past the engine's argument limit when spread into one call, and takes
    // quadratic time one by one, for a reference with very many nodes.
    button.textContent = link.textContent;
    link.replaceWith(button);
    made += 1;
  }
  return made;
}

/**
 * Follows the reference a click under `root` landed on: jumps its heading to the top of the
 * scrolling text and puts the focus on the heading, so Tab and a screen reader go on from there.
 * Returns the heading, or `null` when the click was not on a reference.
 *
 * The jump is never smooth: the license texts render lazily (`content-visibility`), so a smooth
 * scroll is planned against their placeholder heights and stops far short of the heading.
 */
export function followReference(
  root: HTMLElement,
  clicked: EventTarget | null,
): HTMLElement | null {
  if (!(clicked instanceof Element)) return null;
  const button = clicked.closest(`button.${JUMP}`);
  if (!(button instanceof HTMLElement) || !root.contains(button)) return null;
  const key = button.dataset["anchor"];
  const heading = key === undefined ? undefined : headingsByAnchor(root).get(key);
  if (heading === undefined) return null;
  heading.tabIndex = -1;
  heading.scrollIntoView({ block: "start", behavior: "auto" });
  heading.focus({ preventScroll: true });
  return heading;
}
