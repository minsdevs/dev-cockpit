// What the study widget shows, derived from the plan it was given.
// Pure, so the wording can be tested without a window.

import { relTime } from "./utils";

export interface Link {
  label: string;
  url: string;
}

export interface StudyStep {
  id: string;
  label: string;
  text: string;
  links: Link[];
  done: boolean;
}

export interface StudyDay {
  /** "2026-12-28" */
  date: string;
  /** "14:00" */
  start: string | null;
  end: string | null;
  title: string;
  steps: StudyStep[];
  links: Link[];
  notes: string[];
}

export interface StudyPlan {
  /** Seconds since 1970. */
  syncedAt: number | null;
  days: StudyDay[];
}

/** What the widget says at one moment. */
export interface StudyView {
  main:
    | { kind: "study"; day: StudyDay }
    /** `today` is only there when the plan has an entry without steps for it. */
    | { kind: "rest"; today: StudyDay | null; next: StudyDay; when: string }
    /** No study day is left. `last` is null when there never was one. */
    | { kind: "over"; last: string | null };
  /** The study day before today, with the steps of it that are not done. */
  before: { day: StudyDay; left: StudyStep[]; when: string } | null;
  /** "as of 2d ago". Null while the plan is current. */
  stale: string | null;
}

/** The plan is copied once a day; older than this, a copy was missed. */
const STALE_SEC = 36 * 3600;

export function studyView(plan: StudyPlan, nowMs: number): StudyView {
  const today = localDate(nowMs);
  // ISO dates sort like the days they name.
  const days = plan.days
    .filter((d) => d.steps.length > 0)
    .sort((a, b) => a.date.localeCompare(b.date));
  const day = days.find((d) => d.date === today);
  const next = days.find((d) => d.date > today);
  const before = days.filter((d) => d.date < today).pop();
  const old = plan.syncedAt !== null && nowMs / 1000 - plan.syncedAt > STALE_SEC;

  return {
    main: day
      ? { kind: "study", day }
      : next
        ? {
            kind: "rest",
            today: plan.days.find((d) => d.date === today) ?? null,
            next,
            when: whenText(next.date, today),
          }
        : { kind: "over", last: before ? dateText(before.date) : null },
    before: before
      ? {
          day: before,
          left: before.steps.filter((s) => !s.done),
          when: whenText(before.date, today),
        }
      : null,
    stale: old ? `as of ${relTime(Math.floor(plan.syncedAt!), nowMs)}` : null,
  };
}

export function progress(steps: StudyStep[]): { done: number; text: string; nextId: string | null } {
  const done = steps.filter((s) => s.done).length;
  return {
    done,
    text: done === steps.length ? `All ${done} done` : `${done} of ${steps.length} done`,
    nextId: steps.find((s) => !s.done)?.id ?? null,
  };
}

/** The day it is here, "2026-12-28". */
export function localDate(ms: number): string {
  const d = new Date(ms);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/** "Mon, Dec 28" */
export function dateText(date: string): string {
  return midnight(date).toLocaleDateString("en-US", {
    weekday: "short",
    month: "short",
    day: "numeric",
  });
}

/** "yesterday", "tomorrow, Mon, Dec 28", or just the date when it is further away. */
function whenText(date: string, today: string): string {
  if (date === shifted(today, -1)) return "yesterday";
  return date === shifted(today, 1) ? `tomorrow, ${dateText(date)}` : dateText(date);
}

/** "14:00–22:00" */
export function hoursText(day: Pick<StudyDay, "start" | "end">): string {
  if (day.start && day.end) return `${day.start}–${day.end}`;
  if (day.start) return `from ${day.start}`;
  return day.end ? `until ${day.end}` : "";
}

/** Names of steps, each once. */
export function stepNames(steps: StudyStep[]): string {
  return [...new Set(steps.map((s) => s.label))].join(", ");
}

/** By the calendar, because a day is not always 24 hours long. */
function shifted(date: string, days: number): string {
  const d = midnight(date);
  d.setDate(d.getDate() + days);
  return localDate(d.getTime());
}

/** Local midnight. `new Date("2026-12-28")` would be midnight in UTC. */
function midnight(date: string): Date {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y!, m! - 1, d);
}
