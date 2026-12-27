import { describe, expect, it } from "vitest";
import {
  automationList,
  judge,
  type Automation,
  type LastExit,
  type Launchd,
} from "./automations";

const NOW = new Date(2026, 11, 27, 14, 30).getTime();
const hoursAgo = (h: number) => NOW / 1000 - h * 3600;

/** A job that ran once and is idle, unless told otherwise. */
const launchd = (lastExit: LastExit | null, running = false, runs = 1): Launchd => ({
  status: "loaded",
  running,
  runs,
  lastExit,
});
const NOT_LOADED: Launchd = { status: "notLoaded" };
const NO_ANSWER: Launchd = { status: "noAnswer" };
const CLEAN = launchd({ code: 0 });
const NOT_SINCE_LOGIN = launchd(null, false, 0);

const job = (over: Partial<Automation> = {}): Automation => ({
  id: "a",
  title: "Backup",
  schedule: "Every day 02:00",
  launchd: null,
  hasSuccessFile: over.lastSuccess !== undefined,
  lastSuccess: null,
  maxAgeHours: null,
  hasLog: false,
  ...over,
});
const verdict = (over: Partial<Automation>) => {
  const { state, note } = judge(job(over), NOW);
  return [state, note];
};

describe("a job launchd runs", () => {
  it("is judged by its last exit when it has no success file", () => {
    expect(verdict({ launchd: CLEAN })).toEqual(["ok", null]);
    expect(verdict({ launchd: launchd({ code: 1 }) })).toEqual(["failed", "Exit code 1"]);
    expect(verdict({ launchd: launchd({ code: -9 }) })).toEqual(["failed", "Exit code -9"]);
    expect(verdict({ launchd: launchd({ signal: "Killed: 9" }) })).toEqual([
      "failed",
      "Ended by a signal (Killed: 9)",
    ]);
  });

  it("is running while it runs, also after a failure", () => {
    expect(verdict({ launchd: launchd(null, true) })).toEqual(["running", null]);
    expect(verdict({ launchd: launchd({ code: 0 }, true, 5) })).toEqual(["running", null]);
    expect(verdict({ launchd: launchd({ code: 2 }, true, 5) })).toEqual([
      "running",
      "Last run failed: exit code 2",
    ]);
  });

  it("says so when it runs but has not succeeded for too long", () => {
    const long = { launchd: launchd(null, true), lastSuccess: hoursAgo(80), maxAgeHours: 72 };
    expect(verdict(long)).toEqual(["running", "No success in the last 3 days"]);
  });

  it("is late when the success is too old, whatever the exit code says", () => {
    expect(verdict({ launchd: CLEAN, lastSuccess: hoursAgo(27), maxAgeHours: 26 })).toEqual([
      "late",
      "No success in the last 26 hours",
    ]);
  });

  it("has failed rather than being late when both are true", () => {
    const both = { launchd: launchd({ code: 1 }), lastSuccess: hoursAgo(50), maxAgeHours: 48 };
    expect(verdict(both)).toEqual(["failed", "Exit code 1 · No success in the last 2 days"]);
  });

  it("stays failed when the last success is recent", () => {
    const recent = { launchd: launchd({ code: 1 }), lastSuccess: hoursAgo(1), maxAgeHours: 26 };
    expect(verdict(recent)).toEqual(["failed", "Exit code 1"]);
  });

  it("is not OK when it ended well but left no success file", () => {
    expect(verdict({ launchd: CLEAN, lastSuccess: null, maxAgeHours: 26 })).toEqual([
      "unknown",
      "The last run ended without an error · No success file yet",
    ]);
  });

  it("is unknown when launchd has seen it run but not how it ended", () => {
    expect(verdict({ launchd: launchd(null) })).toEqual([
      "unknown",
      "launchd does not say how the last run ended",
    ]);
  });
});

describe("a job that has not run since login", () => {
  it("is calm about it", () => {
    const calm = ["notRun", "Not since you logged in"];
    expect(verdict({ launchd: NOT_SINCE_LOGIN })).toEqual(calm);
    expect(verdict({ launchd: NOT_SINCE_LOGIN, lastSuccess: null, maxAgeHours: 800 })).toEqual(calm);
    expect(verdict({ launchd: NOT_SINCE_LOGIN, lastSuccess: hoursAgo(700) })).toEqual(calm);
  });

  it("is OK while the success before the login is recent enough, then late", () => {
    expect(
      verdict({ launchd: NOT_SINCE_LOGIN, lastSuccess: hoursAgo(700), maxAgeHours: 800 }),
    ).toEqual(["ok", null]);
    expect(
      verdict({ launchd: NOT_SINCE_LOGIN, lastSuccess: hoursAgo(801), maxAgeHours: 800 }),
    ).toEqual(["late", "No success in the last 800 hours"]);
  });

  it("is running during that first run", () => {
    expect(verdict({ launchd: launchd(null, true, 1) })[0]).toBe("running");
  });
});

describe("a job without a launchd label", () => {
  it("is judged by its success file alone", () => {
    expect(verdict({ lastSuccess: hoursAgo(1), maxAgeHours: 26 })).toEqual(["ok", null]);
    expect(verdict({ lastSuccess: hoursAgo(169), maxAgeHours: 168 })).toEqual([
      "late",
      "No success in the last 7 days",
    ]);
    expect(verdict({ lastSuccess: null, maxAgeHours: 26 })).toEqual([
      "unknown",
      "No success file yet",
    ]);
  });

  it("is not called OK when nothing says how old a success may be", () => {
    expect(verdict({ lastSuccess: hoursAgo(2000) })).toEqual([
      "unknown",
      "No maxAgeHours in the list to judge this by",
    ]);
  });

  it("is unknown when there is nothing to judge by", () => {
    expect(verdict({})).toEqual(["unknown", "No launchd job or success file in the list"]);
  });
});

describe("a label that is not loaded, or no answer", () => {
  it("leaves the success file to decide, and says what is wrong", () => {
    const recent = { lastSuccess: hoursAgo(3), maxAgeHours: 26 };
    const old = { lastSuccess: hoursAgo(30), maxAgeHours: 26 };
    expect(verdict({ launchd: NOT_LOADED })).toEqual(["unknown", "Not loaded in launchd"]);
    expect(verdict({ launchd: NOT_LOADED, ...recent })).toEqual(["ok", "Not loaded in launchd"]);
    expect(verdict({ launchd: NOT_LOADED, ...old })).toEqual([
      "late",
      "No success in the last 26 hours · Not loaded in launchd",
    ]);
    expect(verdict({ launchd: NOT_LOADED, lastSuccess: hoursAgo(3) })).toEqual([
      "unknown",
      "Not loaded in launchd",
    ]);
    expect(verdict({ launchd: NOT_LOADED, lastSuccess: null })).toEqual([
      "unknown",
      "Not loaded in launchd · No success file yet",
    ]);
    expect(verdict({ launchd: NO_ANSWER })).toEqual(["unknown", "launchd did not answer"]);
    expect(verdict({ launchd: NO_ANSWER, ...recent })).toEqual(["ok", "launchd did not answer"]);
  });
});

describe("the age of a success", () => {
  it("may reach the limit but not pass it", () => {
    expect(verdict({ lastSuccess: hoursAgo(26), maxAgeHours: 26 })[0]).toBe("ok");
    expect(verdict({ lastSuccess: hoursAgo(26) - 1, maxAgeHours: 26 })[0]).toBe("late");
    expect(verdict({ lastSuccess: hoursAgo(0.6), maxAgeHours: 0.5 })).toEqual([
      "late",
      "No success in the last 30 minutes",
    ]);
  });

  it("is no problem when the clock is slightly behind the file", () => {
    const ahead = job({ lastSuccess: hoursAgo(-0.05), maxAgeHours: 26 });
    expect(judge(ahead, NOW)).toEqual({ state: "ok", note: null });
    const [row] = automationList({ checkedAt: NOW, jobs: [ahead] }, NOW).rows;
    expect(row?.success).toBe("just now");
  });

  it("does not count when the file is dated far ahead", () => {
    const far = { lastSuccess: hoursAgo(-48), maxAgeHours: 26 };
    const note = "The success file is dated in the future";
    expect(verdict(far)).toEqual(["unknown", note]);
    expect(verdict({ launchd: CLEAN, ...far })).toEqual([
      "unknown",
      `The last run ended without an error · ${note}`,
    ]);
  });
});

describe("the list", () => {
  const jobs = [
    job({ id: "ok", launchd: CLEAN }),
    job({ id: "monthly", launchd: NOT_SINCE_LOGIN }),
    job({ id: "odd" }),
    job({ id: "busy", launchd: launchd({ code: 1 }, true), lastSuccess: hoursAgo(26) }),
    job({ id: "old", lastSuccess: hoursAgo(80), maxAgeHours: 72 }),
    job({ id: "fine", lastSuccess: hoursAgo(3), maxAgeHours: 26, hasLog: true }),
    job({ id: "bad", launchd: launchd({ code: 1 }) }),
  ];

  it("shows every job, failed and late ones first", () => {
    const { rows, summary } = automationList({ checkedAt: NOW, jobs }, NOW);
    expect(rows.map((r) => r.id)).toEqual(["bad", "old", "busy", "odd", "ok", "fine", "monthly"]);
    expect(rows.map((r) => r.label)).toEqual([
      "Failed", "Late", "Running", "Unknown", "OK", "OK", "Not run yet",
    ]);
    expect(summary.map((s) => s.text)).toEqual([
      "1 failed", "1 late", "1 running", "1 unknown", "2 OK", "1 not run yet",
    ]);
  });

  it("says when each one last succeeded, also while it runs", () => {
    const { rows } = automationList({ checkedAt: NOW, jobs }, NOW);
    const success = Object.fromEntries(rows.map((r) => [r.id, r.success]));
    expect(success).toMatchObject({ busy: "1d ago", old: "3d ago", fine: "3h ago", ok: "Not tracked" });
    const never = job({ lastSuccess: null });
    const ahead = job({ lastSuccess: hoursAgo(-48) });
    const without = automationList({ checkedAt: NOW, jobs: [never, ahead] }, NOW).rows;
    expect(without.map((r) => [r.success, r.successAt])).toEqual([
      ["None yet", null],
      ["Unclear", null],
    ]);
  });

  it("does not turn a job late while nobody checks", () => {
    const fine = [job({ lastSuccess: hoursAgo(3), maxAgeHours: 26 })];
    const later = NOW + 48 * 3_600_000;
    const [row] = automationList({ checkedAt: NOW, jobs: fine }, later).rows;
    expect([row?.state, row?.success]).toEqual(["ok", "2d ago"]);
  });

  it("is empty without jobs", () => {
    expect(automationList({ checkedAt: NOW, jobs: [] }, NOW)).toEqual({ summary: [], rows: [] });
  });
});
