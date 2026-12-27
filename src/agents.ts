// What the AI sessions widget shows, derived from the sessions it was given.
// Pure, so the wording can be tested without a window.

import { fmtUptime, relTime } from "./utils";

export type AgentState = "waiting" | "failed" | "working" | "done";

export interface AgentSession {
  id: string;
  app: "Claude" | "Codex";
  name: string;
  /** Empty for a chat without a project folder. */
  folder: string;
  state: AgentState;
  /** When it entered this state, in seconds since 1970. */
  since: number;
  canOpen: boolean;
}

export interface AgentRow {
  id: string;
  state: AgentState;
  /** "Waiting" */
  label: string;
  name: string;
  /** "Claude · my-app" */
  detail: string;
  /** "12m" while it goes on, "3h ago" when it is over. */
  time: string;
  since: number;
  /** The app a click opens it in, or null. */
  opensIn: string | null;
}

export interface AgentList {
  /** "1 waiting", "2 working". One entry without a state when nothing goes on. */
  summary: { state: AgentState | null; text: string }[];
  rows: AgentRow[];
  /** How many sessions the list leaves out. */
  hidden: number;
}

/** What needs the user comes first. */
const ORDER: AgentState[] = ["waiting", "failed", "working", "done"];
/** Over for this long, it is not news. */
const OLD_SEC = 24 * 3600;
/** Finished sessions must not push the others out of sight. */
const MAX_DONE = 5;

export function agentList(sessions: AgentSession[], nowMs: number): AgentList {
  const isOver = (s: AgentSession) => s.state === "done" || s.state === "failed";
  const recent = sessions.filter((s) => !isOver(s) || nowMs / 1000 - s.since <= OLD_SEC);
  const shown = ORDER.flatMap((state) => {
    const mine = recent.filter((s) => s.state === state);
    // The longest wait first; otherwise what changed last.
    mine.sort((a, b) => (state === "waiting" ? a.since - b.since : b.since - a.since));
    return state === "done" ? mine.slice(0, MAX_DONE) : mine;
  });

  const summary = ORDER.filter((state) => state !== "done").flatMap((state) => {
    const n = shown.filter((s) => s.state === state).length;
    return n > 0 ? [{ state, text: `${n} ${state}` }] : [];
  });

  return {
    summary:
      summary.length > 0
        ? summary
        : [{ state: null, text: shown.length > 0 ? "All done" : "Nothing running" }],
    rows: shown.map((s) => ({
      id: s.id,
      state: s.state,
      label: s.state.charAt(0).toUpperCase() + s.state.slice(1),
      name: s.name,
      detail: [s.app, s.folder === s.name ? "" : s.folder].filter(Boolean).join(" · "),
      time: isOver(s) ? relTime(Math.floor(s.since), nowMs) : lasting(s.since, nowMs),
      since: s.since,
      opensIn: s.canOpen ? s.app : null,
    })),
    hidden: sessions.length - shown.length,
  };
}

function lasting(sinceSec: number, nowMs: number): string {
  return nowMs - sinceSec * 1000 < 60_000 ? "<1m" : fmtUptime(sinceSec * 1000, nowMs);
}
