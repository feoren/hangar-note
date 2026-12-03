// Templates for new notes and the note of the day (ADR 0015). The built-in templates are UI texts
// in the twelve languages (`templates.*` in i18n/<lang>.json); the person's own come from the
// backend (`templates.json`). The note of the day is titled with the local day, written out in the
// app's language, and lives in General; it is found again by the backend (`find_today_note`),
// by its ID, and by this title only when no record names it. A new note from a template, the note
// of the day's day plan included, gets its placeholders filled as its draft starts (ADR 0025):
// every template reaches a note here, never through the backend. `{{branch}}` takes the branch
// the backend read for the note's project (ADR 0027). Pure, so every rule is tested.

import type { NoteFolder, Template, TodayTemplate } from "./api";
import type { MessageKey, Translate } from "./i18n";
import { folderName, isTitleControl } from "./notes";

/** A built-in template: its name, and its text (`null`: an empty note). */
export interface BuiltInTemplate {
  id: "blank" | "checklist" | "meeting" | "day-plan";
  name: MessageKey;
  text: MessageKey | null;
}

/** In the order the "New from template" menu shows them. */
export const BUILT_IN_TEMPLATES: readonly BuiltInTemplate[] = [
  { id: "blank", name: "templates.blank", text: null },
  { id: "checklist", name: "templates.checklist", text: "templates.checklistText" },
  { id: "meeting", name: "templates.meeting", text: "templates.meetingText" },
  { id: "day-plan", name: "templates.dayPlan", text: "templates.dayPlanText" },
];

/** A choice of the menu: a built-in template or one of the person's own. */
export type TemplateChoice =
  { kind: "builtIn"; template: BuiltInTemplate } | { kind: "own"; template: Template };

/** The text a new note of `choice` starts with, in the app's language. */
export function templateText(choice: TemplateChoice, t: Translate): string {
  if (choice.kind === "own") return choice.template.text;
  return choice.template.text === null ? "" : t(choice.template.text);
}

/** The text a new note of the day starts with: nothing, or the day plan (the setting). */
export function todayText(setting: TodayTemplate | undefined, t: Translate): string {
  return setting === "day-plan" ? t("templates.dayPlanText") : "";
}

const pad = (value: number, width: number) => String(value).padStart(width, "0");

/** The local day of `date` as `YYYY-MM-DD`: tomorrow is another day, wherever the PC is. */
export function localDay(date: Date): string {
  return `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1, 2)}-${pad(date.getDate(), 2)}`;
}

/** The local time of `date` as `HH:MM`, on the 24 hour clock. */
export function localTime(date: Date): string {
  return `${pad(date.getHours(), 2)}:${pad(date.getMinutes(), 2)}`;
}

/**
 * The placeholders a template's text may hold (ADR 0025, `{{branch}}` ADR 0027), each written
 * exactly so: `{{date}}`. A further one is a name here and a value in `placeholderValues`.
 */
export const PLACEHOLDER_NAMES = ["date", "time", "project", "branch"] as const;
export type PlaceholderName = (typeof PLACEHOLDER_NAMES)[number];
export type PlaceholderValues = Readonly<Record<PlaceholderName, string>>;

/**
 * What the placeholders stand for in a note made at `now` in the area named `project` (`""` for
 * the private notes of no project), whose folder has `branch` checked out (`""` without one): the
 * local day as `YYYY-MM-DD` and the local time as `HH:MM`, the same in every language, so a
 * template reads alike whichever language made the note.
 */
export function placeholderValues(now: Date, project: string, branch: string): PlaceholderValues {
  return { date: localDay(now), time: localTime(now), project, branch };
}

/** The longest name `{{project}}` and `{{branch}}` give, as a quick search row (`MAX_PROJECT_CHARS`). */
export const MAX_PROJECT_PLACEHOLDER_CHARS = 80;

/**
 * Invisible characters that can turn or hide text: direction marks, embeddings, overrides and
 * isolates, zero width space, word joiner and its kin, the byte order mark and the soft hyphen.
 * The joiners U+200C and U+200D stay: scripts and emoji need them.
 */
const INVISIBLE = /[\u00AD\u061C\u200B\u200E\u200F\u202A-\u202E\u2060-\u2064\u2066-\u2069\uFEFF]/gu;

/**
 * A name from outside as a placeholder's value: invisible and direction characters dropped (so
 * no U+202E turns the note's text around), a control character or a line break becomes a space
 * (as `cleanTitle` refuses them), and a name longer than a row's is cut with an ellipsis.
 */
function placeholderName(text: string): string {
  const chars = Array.from(text.replace(INVISIBLE, ""), (char) =>
    isTitleControl(char) ? " " : char,
  );
  const name = chars.join("").trim();
  const kept = Array.from(name);
  return kept.length > MAX_PROJECT_PLACEHOLDER_CHARS
    ? `${kept.slice(0, MAX_PROJECT_PLACEHOLDER_CHARS - 1).join("")}…`
    : name;
}

/**
 * The name `{{project}}` stands for in a note of `folder`: the project's name as the sidebar
 * shows it, nothing for the private notes of no project ("Private" is a level, not a project, and
 * a word of the app's language would stay in the note when the language changes). The path comes
 * from an untrusted `folder.json`, so it is cleaned as every name from outside (`placeholderName`).
 */
export function projectPlaceholder(folder: NoteFolder): string {
  return folder.path === null ? "" : placeholderName(folderName(folder.path));
}

/**
 * What `{{branch}}` stands for: the branch the note's project folder has checked out, as the
 * backend read it from the folder's git files (ADR 0027), cleaned as every name from outside;
 * nothing without one (the private notes, no repository, a detached HEAD).
 */
export function branchPlaceholder(branch: string | null): string {
  return branch === null ? "" : placeholderName(branch);
}

const PLACEHOLDER = /\{\{([a-z]+)\}\}/g;

function isPlaceholderName(name: string): name is PlaceholderName {
  return PLACEHOLDER_NAMES.some((each) => each === name);
}

/**
 * `text` with every known placeholder filled from `values`, in one pass, so a value that holds
 * `{{time}}` itself stays as it is. Unknown names (`{{weather}}`) and other spellings
 * (`{{ date }}`, `{{Date}}`) stay as written; no escape is needed. A value that would make the
 * note longer than a note may be (`maxBytes` of UTF-8) is left out, its placeholder stays.
 */
export function fillPlaceholders(
  text: string,
  values: PlaceholderValues,
  maxBytes: number,
): string {
  const encoder = new TextEncoder();
  let bytes = encoder.encode(text).length;
  return text.replace(PLACEHOLDER, (match, name: string) => {
    if (!isPlaceholderName(name)) return match;
    const value = values[name];
    const grown = bytes - match.length + encoder.encode(value).length;
    if (grown > maxBytes) return match;
    bytes = grown;
    return value;
  });
}

/**
 * The title of the note of the day: the weekday and the full date in `language` ("Sonntag, 29.
 * November 2026"), one line, white space as plain spaces, so it is the same title every time.
 */
export function todayTitle(date: Date, language: string): string {
  return new Intl.DateTimeFormat(language, {
    weekday: "long",
    day: "numeric",
    month: "long",
    year: "numeric",
  })
    .format(date)
    .replace(/\s+/gu, " ")
    .trim();
}

/** Whether `value` is a template as the backend sends it; an older or broken answer is none. */
export function isTemplate(value: unknown): value is Template {
  return (
    typeof value === "object" &&
    value !== null &&
    "id" in value &&
    typeof value.id === "string" &&
    "name" in value &&
    typeof value.name === "string" &&
    "text" in value &&
    typeof value.text === "string"
  );
}

/** The person's templates from the backend's answer; anything else counts as none. */
export function ownTemplates(value: unknown): Template[] {
  return Array.isArray(value) ? value.filter(isTemplate) : [];
}
