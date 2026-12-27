import { describe, expect, it } from "vitest";
import { agentList, type AgentSession } from "./agents";

const NOW = 1_800_000_000_000;
const MIN = 60;
const HOUR = 3600;

let next = 0;
const session = (state: AgentSession["state"], ago: number, patch: Partial<AgentSession> = {}): AgentSession => ({
  id: `s${next++}`,
  app: "Claude",
  name: "Fix the login",
  folder: "my-app",
  state,
  since: NOW / 1000 - ago,
  canOpen: true,
  ...patch,
});
const texts = (sessions: AgentSession[]) => agentList(sessions, NOW).summary.map((s) => s.text);

describe("AI sessions widget", () => {
  it("puts what needs the user first, whatever changed last", () => {
    const { rows } = agentList(
      [
        session("done", 1 * MIN),
        session("working", 2 * MIN),
        session("done", 2 * HOUR),
        session("waiting", 3 * MIN),
        session("failed", 5 * MIN),
        session("waiting", 9 * MIN),
      ],
      NOW,
    );
    expect(rows.map((r) => `${r.label} ${r.time}`)).toEqual([
      "Waiting 9m",
      "Waiting 3m",
      "Failed 5m ago",
      "Working 2m",
      "Done 1m ago",
      "Done 2h ago",
    ]);
  });

  it("counts what is not done in the summary", () => {
    expect(texts([session("working", 1), session("done", 1), session("waiting", 1), session("working", 1)])).toEqual([
      "1 waiting",
      "2 working",
    ]);
    expect(texts([session("failed", 1)])).toEqual(["1 failed"]);
    expect(texts([session("done", 1)])).toEqual(["All done"]);
    expect(texts([])).toEqual(["Nothing running"]);
    expect(texts([session("done", 25 * HOUR)])).toEqual(["Nothing running"]);
  });

  it("leaves out what was over a day ago, but never what still goes on", () => {
    const list = agentList(
      [
        session("done", 25 * HOUR),
        session("failed", 25 * HOUR),
        session("waiting", 50 * HOUR),
        session("working", 25 * HOUR),
      ],
      NOW,
    );
    expect(list.rows.map((r) => `${r.label} ${r.time}`)).toEqual(["Waiting 2d 2h", "Working 1d 1h"]);
    expect(list.hidden).toBe(2);
  });

  it("shows only the last few finished ones and counts the rest", () => {
    const list = agentList(
      Array.from({ length: 8 }, (_, i) => session("done", i * HOUR)),
      NOW,
    );
    expect(list.rows.map((r) => r.time)).toEqual(["just now", "1h ago", "2h ago", "3h ago", "4h ago"]);
    expect(list.hidden).toBe(3);
  });

  it("names the app and the folder, once", () => {
    const detail = (patch: Partial<AgentSession>) => agentList([session("working", 1, patch)], NOW).rows[0]!.detail;
    expect(detail({})).toBe("Claude · my-app");
    expect(detail({ app: "Codex", folder: "" })).toBe("Codex");
    expect(detail({ name: "my-app" })).toBe("Claude");
  });

  it("does not count seconds, and offers a way in only where there is one", () => {
    const [row] = agentList([session("working", 40, { app: "Codex", canOpen: false })], NOW).rows;
    expect(row!.time).toBe("<1m");
    expect(row!.opensIn).toBeNull();
    expect(agentList([session("working", 40)], NOW).rows[0]!.opensIn).toBe("Claude");
  });
});
