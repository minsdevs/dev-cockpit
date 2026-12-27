// What the to-do widget shows, derived from the list it was given.
// Pure, so the wording can be tested without a window.

import type { Link } from "./study";
import type { HealthLevel } from "./types";

export interface TodoItem {
  id: string;
  title: string;
  /** "2027-01-15" or "2027-01-15T18:00", local time. */
  due: string | null;
  detail: string;
  links: Link[];
  done: boolean;
}

export interface Due {
  /** What to read from across the desk: "19 days", "Today 18:00", "3 days late". */
  label: string;
  /** "Fri, Jan 15", with the time when there is one. */
  date: string;
  level: HealthLevel;
  /** The moment it is late, in milliseconds. A day without a time lasts until midnight. */
  at: number;
}

export interface TodoRow {
  item: TodoItem;
  due: Due | null;
}

export interface TodoView {
  /** "6 to do", or "Nothing left". */
  headline: string;
  /** "2 late" */
  late: string | null;
  /** The nearest due date that has not passed: "next: Jan 15". */
  next: string | null;
  /** Late first, then by due date. */
  dated: TodoRow[];
  anyTime: TodoRow[];
  done: TodoItem[];
}

const DAY_MS = 86_400_000;
/** This many days ahead, a due date gets the warning color. */
const SOON_DAYS = 3;

export function todoView(items: TodoItem[], nowMs: number): TodoView {
  const open = items.filter((i) => !i.done);
  const rows = open.map((item) => ({ item, due: item.due ? dueOf(item.due, nowMs) : null }));
  const dated = rows
    .filter((r): r is { item: TodoItem; due: Due } => r.due !== null)
    // Infinity - Infinity is NaN, which counts as equal here.
    .sort((a, b) => a.due.at - b.due.at || 0);
  const late = dated.filter((r) => r.due.at < nowMs).length;
  const next = dated.find((r) => r.due.at >= nowMs && r.due.at !== Infinity);
  return {
    headline: open.length > 0 ? `${open.length} to do` : "Nothing left",
    late: late > 0 ? `${late} late` : null,
    next: next ? `next: ${nextText(next.due, nowMs)}` : null,
    dated,
    anyTime: rows.filter((r) => r.due === null),
    done: items.filter((i) => i.done),
  };
}

/** Counts calendar days of this Mac's time zone, not blocks of 24 hours. */
export function dueOf(due: string, nowMs: number): Due {
  const parsed = parseDue(due);
  // A date in another form is still a date the user must see.
  if (!parsed) return { label: due, date: "", level: "ok", at: Infinity };

  const { day, time, at } = parsed;
  const days = daysBetween(new Date(nowMs), day);
  const on = day.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" });
  const withTime = (text: string) => (time ? `${text} ${time}` : text);

  if (at < nowMs) {
    return {
      label: days < 0 ? `${count(-days, "day")} late` : `${hoursOrMinutes(nowMs - at)} late`,
      date: withTime(on),
      level: "down",
      at,
    };
  }
  return {
    label: days === 0 ? withTime("Today") : days === 1 ? withTime("Tomorrow") : count(days, "day"),
    // Said once: the label has the time already when it names the day.
    date: days <= 1 ? on : withTime(on),
    level: days <= SOON_DAYS ? "warn" : "ok",
    at,
  };
}

function nextText(due: Due, nowMs: number): string {
  const day = new Date(due.at);
  return daysBetween(new Date(nowMs), day) <= 1
    ? due.label.charAt(0).toLowerCase() + due.label.slice(1)
    : day.toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

function parseDue(due: string): { day: Date; time: string | null; at: number } | null {
  const m = /^(\d{4})-(\d\d)-(\d\d)(?:T(\d\d):(\d\d)(?::\d\d)?)?$/.exec(due.trim());
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]) - 1, Number(m[3])];
  const [h, min] = [Number(m[4] ?? 0), Number(m[5] ?? 0)];
  const day = new Date(y, mo, d);
  // Feb 30 would quietly become Mar 2.
  if (day.getMonth() !== mo || day.getDate() !== d || h > 23 || min > 59) return null;
  return m[4] === undefined
    ? { day, time: null, at: new Date(y, mo, d + 1).getTime() - 1 }
    : { day, time: `${m[4]}:${m[5]}`, at: new Date(y, mo, d, h, min).getTime() };
}

/** Through UTC, because a day is 23 or 25 hours long when the clocks change. */
function daysBetween(from: Date, to: Date): number {
  const midnight = (d: Date) => Date.UTC(d.getFullYear(), d.getMonth(), d.getDate());
  return (midnight(to) - midnight(from)) / DAY_MS;
}

function hoursOrMinutes(ms: number): string {
  const min = Math.max(1, Math.floor(ms / 60_000));
  return min < 60 ? count(min, "minute") : count(Math.floor(min / 60), "hour");
}

function count(n: number, word: string): string {
  return `${n} ${word}${n === 1 ? "" : "s"}`;
}
