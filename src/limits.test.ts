import { describe, expect, it } from "vitest";
import { limitsTable, periodName, timeLeft } from "./limits";
import type { AiLimits } from "./types";

const NOW = 1_800_000_000_000;
const sec = NOW / 1000;

type Service = AiLimits["services"][number];
const service = (patch: Partial<Service> = {}): Service => ({
  name: "Claude",
  icon: null,
  plan: null,
  updatedAt: sec - 60,
  failed: false,
  limits: [],
  ...patch,
});
const limit = (minutes: number | null, usedPercent: number, resetsAt: number | null = sec + 3600, group = "") => ({
  group,
  minutes,
  usedPercent,
  resetsAt,
});
const cellOf = (usedPercent: number, resetsAt: number | null = sec + 3600) =>
  limitsTable({ services: [service({ limits: [limit(300, usedPercent, resetsAt)] })] }, NOW).rows[0]!
    .cells[0]!;

describe("AI limits widget", () => {
  it("puts periods across, shortest first, and leaves a gap where a service has none", () => {
    const { columns, rows } = limitsTable(
      {
        services: [
          service({ limits: [limit(10080, 33), limit(300, 48)] }),
          service({ name: "Codex", plan: "team", limits: [limit(43200, 5)] }),
        ],
      },
      NOW,
    );
    expect(columns).toEqual(["5 hours", "7 days", "30 days"]);
    expect(rows.map((r) => r.cells.map((c) => c?.text ?? null))).toEqual([
      ["48%", "33%", null],
      [null, null, "5%"],
    ]);
    expect(rows[1]!.detail).toBe("Team");
  });

  it("gives every group of models its own row", () => {
    const { rows } = limitsTable(
      {
        services: [
          service({
            name: "Antigravity",
            plan: "pro",
            limits: [limit(300, 1, null, "Gemini"), limit(300, 2, null, "Claude/GPT")],
          }),
        ],
      },
      NOW,
    );
    expect(rows.map((r) => [r.name, r.detail, r.cells[0]!.text])).toEqual([
      ["Antigravity", "Pro · Gemini", "1%"],
      ["Antigravity", "Pro · Claude/GPT", "2%"],
    ]);
  });

  it("changes state at 70 and 90, and says when nothing is left", () => {
    expect([69.9, 70, 89.9, 90, 100].map((u) => cellOf(u).level)).toEqual([
      "ok", "warn", "warn", "down", "down",
    ]);
    expect(cellOf(100)).toMatchObject({ text: "Used up", usedUp: true, resets: "resets in 1h" });
  });

  it("never rounds to a 0 or a 100 that is not true", () => {
    expect([0, 0.4, 1, 48.6, 99.7].map((u) => cellOf(u).text)).toEqual([
      "0%", "<1%", "1%", "49%", "99%",
    ]);
  });

  it("says when an unused limit resets, also while its time does not run yet", () => {
    expect(cellOf(0)).toMatchObject({ resets: "resets in 1h", resetsAt: sec + 3600 });
    // `service` was read 60 s ago: a full period from then means nothing was used.
    const read = sec - 60;
    expect(cellOf(0, read + 5 * 3600 + 2)).toMatchObject({
      resets: "resets 5h after first use",
      resetsAt: null,
    });
    expect(cellOf(1, read + 5 * 3600 + 2).resets).toBe("resets in 5h");
    const week = limitsTable({ services: [service({ limits: [limit(10080, 0, read + 7 * 86400)] })] }, NOW);
    expect(week.rows[0]!.cells[0]!.resets).toBe("resets 7d after first use");
  });

  it("shows no reset it does not know, and empties a limit whose reset has passed", () => {
    expect(cellOf(48, null).resets).toBeNull();
    expect(cellOf(94, sec - 1)).toMatchObject({ text: "0%", level: "ok", resets: null });
  });

  it("says in words when the numbers are not current", () => {
    const stale = (patch: Partial<Service>) =>
      limitsTable({ services: [service({ limits: [limit(300, 1)], ...patch })] }, NOW).rows[0]!.stale;
    expect(stale({})).toBeNull();
    expect(stale({ updatedAt: sec - 2 * 3600 })).toBe("as of 2h ago");
    expect(stale({ failed: true, updatedAt: sec - 360 })).toBe("as of 6m ago");
    expect(stale({ updatedAt: null })).toBe("age unknown");
    expect(stale({ limits: [], failed: true })).toBe("could not be read");
    expect(stale({ limits: [] })).toBe("no limits reported");
  });

  it("names periods and the time left", () => {
    expect([0, 90, 60, 300, 1440, 43200].map(periodName)).toEqual([
      "Limit", "90 minutes", "1 hour", "5 hours", "1 day", "30 days",
    ]);
    const min = 60_000;
    expect([1, 42 * min, 60 * min, 238 * min, 1440 * min, 9720 * min].map(timeLeft)).toEqual([
      "1m", "42m", "1h", "3h 58m", "1d", "6d 18h",
    ]);
  });
});
