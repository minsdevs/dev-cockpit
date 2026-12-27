import { Fragment, useRef, useState } from "react";
import { agentList, type AgentRow } from "../agents";
import { useClock, useConfig, useFitWindow, usePausedState, usePolled, useTheme } from "../hooks";
import { ipc } from "../ipc";
import { plural } from "../utils";
import "../styles/agents.css";

/** Which AI coding sessions wait for the user, work or are done. */
export function AgentsWidget() {
  const { config } = useConfig();
  const [paused] = usePausedState();
  const { state } = usePolled(ipc.getAgentSessions, 5_000, paused);
  const now = useClock(10_000);
  const [problem, setProblem] = useState<string | null>(null);
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);
  useFitWindow(root);

  const open = (id: string) => {
    setProblem(null);
    ipc.openAgentSession(id).catch((e) => setProblem(String(e)));
  };
  const list = state?.value ? agentList(state.value, now) : null;

  return (
    <div className="widget agents" ref={root}>
      <header className="widget-head" data-tauri-drag-region>
        <span data-tauri-drag-region>AI sessions</span>
        {paused && <span data-tauri-drag-region>Paused</span>}
      </header>
      {list ? (
        <>
          <h2>
            {list.summary.map((s, i) => (
              <Fragment key={s.text}>
                {i > 0 && <span className="agents-sep"> · </span>}
                <span className={s.state ?? undefined}>{s.text}</span>
              </Fragment>
            ))}
          </h2>
          {list.rows.length > 0 ? (
            <ul>
              {list.rows.map((r) => (
                <li key={r.id}>
                  <Row row={r} onOpen={open} />
                </li>
              ))}
            </ul>
          ) : (
            <p className="agents-note">
              Claude Code, Codex and Antigravity sessions on this Mac show up here while they work
              and for a day after.
            </p>
          )}
          {list.hidden > 0 && (
            <p className="agents-hidden">{plural(list.hidden, "older session")} not shown</p>
          )}
          {problem && <p className="agents-hidden failed">{problem}</p>}
        </>
      ) : (
        <p className="agents-note">
          {state?.error
            ? "The sessions could not be read. It will try again in a few seconds."
            : "Looking for AI sessions…"}
        </p>
      )}
    </div>
  );
}

function Row({ row, onOpen }: { row: AgentRow; onOpen: (id: string) => void }) {
  const { id, state, opensIn } = row;
  const cells = (
    <>
      <span className={`agents-state ${state}`}>
        <span className="agents-mark" />
        {row.label}
      </span>
      <span className="widget-text">
        <span className="widget-name" title={row.name}>
          {row.name}
        </span>
        <span className="widget-detail">{row.detail}</span>
      </span>
      <span className="agents-time" title={`Since ${new Date(row.since * 1000).toLocaleString()}`}>
        {row.time}
      </span>
    </>
  );
  return opensIn ? (
    <button className="agents-row" title={`Open in ${opensIn}`} onClick={() => onOpen(id)}>
      {cells}
    </button>
  ) : (
    <div className="agents-row">{cells}</div>
  );
}
