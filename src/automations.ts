// What the automations widget shows, derived from the jobs it was given.
// Pure, so the rules and the wording can be tested without a window.

import { plural, relTime } from "./utils";

export type LastExit = { code: number } | { signal: string };

/** What launchd says about a job. */
export type Launchd =
  | {
      status: "loaded";
      running: boolean;
      /** Since the user logged in. */
      runs: number | null;
      lastExit: LastExit | null;
    }
  | { status: "notLoaded" }
  | { status: "noAnswer" };

export interface Automation {
  id: string;
  title: string;
  /** "Every day 02:00" */
  schedule: string;
  /** Null when the list names no launchd job. */
  launchd: Launchd | null;
  hasSuccessFile: boolean;
  /** Date of the success file, in seconds since 1970. Null while there is none. */
  lastSuccess: number | null;
  maxAgeHours: number | null;
  hasLog: boolean;
}

export interface Automations {
  /** In milliseconds since 1970. */
  checkedAt: number;
  jobs: Automation[];
}

export type AutomationState = "failed" | "late" | "running" | "unknown" | "ok" | "notRun";

export interface Verdict {
  state: AutomationState;
  /** Why, in words. Null when the state says it all. */
  note: string | null;
}

export interface AutomationRow extends Verdict {
  id: string;
  title: string;
  schedule: string;
  /** "Failed" */
  label: string;
  /** "3h ago", or why there is no time. */
  success: string;
  /** Null when no time is shown. In seconds since 1970. */
  successAt: number | null;
  hasLog: boolean;
}

export interface AutomationList {
  /** "1 failed", "4 OK". Empty when there are no jobs. */
  summary: { state: AutomationState; text: string }[];
  rows: AutomationRow[];
}

/** What needs a look comes first. */
const ORDER: AutomationState[] = ["failed", "late", "running", "unknown", "ok", "notRun"];
const LABELS: Record<AutomationState, string> = {
  failed: "Failed",
  late: "Late",
  running: "Running",
  unknown: "Unknown",
  ok: "OK",
  notRun: "Not run yet",
};
/** A clock that was corrected can leave a file dated a little ahead, not hours. */
const MAX_AHEAD_SEC = 3600;

/**
 * How a job is doing. "OK" needs something that says so: a clean last exit, or
 * a success that is recent enough. A missing success file outweighs the exit.
 */
export function judge(job: Automation, nowMs: number): Verdict {
  const { launchd, hasSuccessFile, maxAgeHours: limit } = job;
  const loaded = launchd?.status === "loaded" ? launchd : null;
  const exit = loaded?.lastExit ?? null;
  const failure = exit && failureOf(exit);
  const success = successOf(job, nowMs);
  const late = success !== null && limit !== null && nowMs / 1000 - success > limit * 3600;
  const lateNote = late && `No success in the last ${span(limit)}`;
  const launchdNote =
    launchd?.status === "notLoaded"
      ? "Not loaded in launchd"
      : launchd?.status === "noAnswer" && "launchd did not answer";

  if (loaded?.running) {
    return verdict("running", failure && `Last run failed: ${failure}`, lateNote);
  }
  if (failure) return verdict("failed", capitalized(failure), lateNote);
  if (late) return verdict("late", lateNote, launchdNote);

  const inTime = success !== null && limit !== null;
  // A monthly job after a restart of the Mac: nothing is wrong with it.
  if (loaded?.runs === 0 && !exit && !inTime) return verdict("notRun", "Not since you logged in");

  const cleanExit = exit !== null && (success !== null || !hasSuccessFile);
  if (inTime || cleanExit) return verdict("ok", launchdNote);

  return verdict(
    "unknown",
    launchdNote,
    exit && "The last run ended without an error",
    hasSuccessFile
      ? job.lastSuccess === null
        ? "No success file yet"
        : success === null
          ? "The success file is dated in the future"
          : !launchdNote && "No maxAgeHours in the list to judge this by"
      : !launchd
        ? "No launchd job or success file in the list"
        : loaded && "launchd does not say how the last run ended",
  );
}

export function automationList({ jobs, checkedAt }: Automations, nowMs: number): AutomationList {
  const rows = jobs.map((job) => {
    // Judged by the moment it was read: while monitoring is paused, a job
    // must not become late only because nobody looked.
    const verdict = judge(job, checkedAt);
    const successAt = successOf(job, checkedAt);
    return {
      ...verdict,
      id: job.id,
      title: job.title,
      schedule: job.schedule,
      label: LABELS[verdict.state],
      success:
        successAt !== null
          ? relTime(Math.floor(successAt), nowMs)
          : !job.hasSuccessFile
            ? "Not tracked"
            : job.lastSuccess === null
              ? "None yet"
              : "Unclear",
      successAt,
      hasLog: job.hasLog,
    };
  });
  const inOrder = ORDER.map((state) => ({ state, rows: rows.filter((r) => r.state === state) }));
  return {
    summary: inOrder.flatMap(({ state, rows: { length } }) => {
      const word = state === "ok" ? "OK" : LABELS[state].toLowerCase();
      return length > 0 ? [{ state, text: `${length} ${word}` }] : [];
    }),
    rows: inOrder.flatMap((s) => s.rows),
  };
}

/** The last success, unless its date cannot be right. */
function successOf({ lastSuccess }: Automation, nowMs: number): number | null {
  const usable = lastSuccess !== null && lastSuccess - nowMs / 1000 <= MAX_AHEAD_SEC;
  return usable ? lastSuccess : null;
}

function failureOf(exit: LastExit): string | null {
  if ("signal" in exit) return `ended by a signal (${exit.signal})`;
  return exit.code === 0 ? null : `exit code ${exit.code}`;
}

function verdict(state: AutomationState, ...notes: (string | false | null)[]): Verdict {
  return { state, note: notes.filter(Boolean).join(" · ") || null };
}

/** "26 hours", "7 days", "30 minutes" */
function span(hours: number): string {
  if (hours < 1) return plural(Math.max(1, Math.round(hours * 60)), "minute");
  if (hours >= 48 && hours % 24 === 0) return plural(hours / 24, "day");
  return plural(Math.round(hours * 10) / 10, "hour");
}

function capitalized(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
