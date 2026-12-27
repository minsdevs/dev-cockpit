// What the AI limits widget shows, derived from the numbers it was given.
// Pure, so the wording and thresholds can be tested without a window.

import type { AiLimits, HealthLevel } from "./types";
import { relTime } from "./utils";

export interface LimitCell {
  /** 0–100, for the length of the bar. */
  used: number;
  /** "48%", or "Used up" when nothing is left. */
  text: string;
  usedUp: boolean;
  level: HealthLevel;
  /** "resets in 3h 58m", or "resets 5h after first use" while the time does not run yet. */
  resets: string | null;
  /** Null as long as no moment is fixed. */
  resetsAt: number | null;
}

/** One service, or one group of models that a service counts apart. */
export interface LimitRow {
  key: string;
  icon: string | null;
  name: string;
  detail: string;
  /** Says so in words when the numbers are not current. */
  stale: string | null;
  /** One per column; null where the service has no such limit. */
  cells: (LimitCell | null)[];
}

export interface LimitsTable {
  columns: string[];
  rows: LimitRow[];
}

const WARN = 70;
const DOWN = 90;
/** The numbers are read again every few minutes; older than this is not now. */
const STALE_SEC = 15 * 60;
/** How long reading the numbers can take. */
const READ_SEC = 60;

export function limitsTable(data: AiLimits, nowMs: number): LimitsTable {
  const periods = [
    ...new Set(data.services.flatMap((s) => s.limits.map((l) => l.minutes ?? 0))),
  ].sort((a, b) => a - b);

  const rows = data.services.flatMap((s) => {
    const age = s.updatedAt === null ? null : nowMs / 1000 - s.updatedAt;
    const old = s.failed || age === null || age > STALE_SEC;
    const groups = [...new Set(s.limits.map((l) => l.group))];
    return (groups.length > 0 ? groups : [""]).map((group) => {
      const mine = s.limits.filter((l) => l.group === group);
      return {
        key: `${s.name}/${group}`,
        icon: s.icon,
        name: s.name,
        detail: [s.plan ? s.plan.charAt(0).toUpperCase() + s.plan.slice(1) : "", group]
          .filter(Boolean)
          .join(" · "),
        stale:
          mine.length === 0
            ? s.failed
              ? "could not be read"
              : "no limits reported"
            : old
              ? s.updatedAt === null
                ? "age unknown"
                : `as of ${relTime(Math.floor(s.updatedAt), nowMs)}`
              : null,
        cells: periods.map((minutes) => {
          const limit = mine.find((l) => (l.minutes ?? 0) === minutes);
          return limit ? cell(limit, s.updatedAt, nowMs) : null;
        }),
      };
    });
  });

  return { columns: periods.map(periodName), rows };
}

function cell(
  { usedPercent, resetsAt, minutes }: AiLimits["services"][number]["limits"][number],
  readAt: number | null,
  nowMs: number,
): LimitCell {
  // A limit whose reset time has passed is empty again, whatever was read before.
  const passed = resetsAt !== null && resetsAt * 1000 <= nowMs;
  const used = passed ? 0 : usedPercent;
  // Codex and Antigravity start the time at the first use. Until then they
  // report a full period from the moment they are asked, which never comes closer.
  const periodSec = (minutes ?? 0) * 60;
  const waiting =
    used === 0 &&
    periodSec > 0 &&
    resetsAt !== null &&
    readAt !== null &&
    Math.abs(resetsAt - readAt - periodSec) <= READ_SEC;
  return {
    used,
    text: used >= 100 ? "Used up" : percentText(used),
    usedUp: used >= 100,
    level: used >= DOWN ? "down" : used >= WARN ? "warn" : "ok",
    resets: waiting
      ? `resets ${timeLeft(periodSec * 1000)} after first use`
      : resetsAt !== null && !passed
        ? `resets in ${timeLeft(resetsAt * 1000 - nowMs)}`
        : null,
    resetsAt: waiting || passed ? null : resetsAt,
  };
}

/** Rounded, but never to a 0 or a 100 that is not true. */
function percentText(used: number): string {
  if (used > 0 && used < 1) return "<1%";
  return `${used > 0 ? Math.min(99, Math.round(used)) : 0}%`;
}

export function periodName(minutes: number): string {
  if (minutes === 0) return "Limit";
  const unit = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;
  if (minutes % 1440 === 0) return unit(minutes / 1440, "day");
  if (minutes % 60 === 0) return unit(minutes / 60, "hour");
  return unit(minutes, "minute");
}

export function timeLeft(ms: number): string {
  const min = Math.max(1, Math.ceil(ms / 60_000));
  if (min < 60) return `${min}m`;
  const [d, h, m] = [Math.floor(min / 1440), Math.floor(min / 60) % 24, min % 60];
  if (d > 0) return h > 0 ? `${d}d ${h}h` : `${d}d`;
  return m > 0 ? `${h}h ${m}m` : `${h}h`;
}
