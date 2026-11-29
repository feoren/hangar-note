// Templates for new notes and the note of the day (ADR 0015). The built-in templates are UI texts
// in the twelve languages (`templates.*` in i18n/<lang>.json); the person's own come from the
// backend (`templates.json`). The note of the day is titled with the local day, written out in the
// app's language, and lives in General; it is found again by the backend (`find_today_note`),
// by its ID, and by this title only when no record names it. Pure, so every rule is tested.

import type { Template, TodayTemplate } from "./api";
import type { MessageKey, Translate } from "./i18n";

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

/** The local day of `date` as `YYYY-MM-DD`: tomorrow is another day, wherever the PC is. */
export function localDay(date: Date): string {
  const pad = (value: number, width: number) => String(value).padStart(width, "0");
  return `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1, 2)}-${pad(date.getDate(), 2)}`;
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
