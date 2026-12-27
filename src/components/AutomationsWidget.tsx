import { Fragment, useRef, useState } from "react";
import {
  automationList,
  type Automations,
  type AutomationRow,
  type AutomationState,
} from "../automations";
import { useClock, useConfig, useFitWindow, usePausedState, usePolled, useTheme } from "../hooks";
import { ipc } from "../ipc";
import { relTime } from "../utils";
import "../styles/automations.css";

/** Did the background jobs run, and did they succeed? */
export function AutomationsWidget() {
  const { config } = useConfig();
  const [paused] = usePausedState();
  const { state } = usePolled(ipc.getAutomations, 60_000, paused);
  const now = useClock(30_000);
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);
  useFitWindow(root);

  const checkedAt = state?.value?.checkedAt;
  return (
    <div className="widget automations" ref={root}>
      <header className="widget-head" data-tauri-drag-region>
        <span data-tauri-drag-region>Automations</span>
        {paused && (
          <span data-tauri-drag-region>
            Paused{checkedAt && `, checked ${relTime(Math.floor(checkedAt / 1000), now)}`}
          </span>
        )}
      </header>
      {state?.value ? (
        <List jobs={state.value} now={now} />
      ) : state?.error ? (
        <>
          <p className="automations-note">The list could not be read. It will try again in a minute.</p>
          <p className="widget-detail automations-cause">{state.error}</p>
        </>
      ) : state ? (
        <Empty text="Nothing to show yet. List your background jobs in this file:" />
      ) : (
        <p className="automations-note">
          {paused ? "Resume monitoring to check your jobs." : "Checking your jobs…"}
        </p>
      )}
    </div>
  );
}

const EXAMPLE = `[{ "id": "backup",
   "title": "Nightly backup",
   "schedule": "Every day 02:00",
   "launchdLabel": "com.example.backup" }]`;

function Empty({ text }: { text: string }) {
  return (
    <>
      <p className="automations-note">{text}</p>
      <p className="automations-code">
        ~/Library/Application Support/com.min0504.devcockpit/automations.json
      </p>
      <p className="automations-note">For example:</p>
      <pre className="automations-code">{EXAMPLE}</pre>
    </>
  );
}

function List({ jobs, now }: { jobs: Automations; now: number }) {
  const [failed, setFailed] = useState<{ id: string; text: string } | null>(null);
  const { summary, rows } = automationList(jobs, now);
  if (rows.length === 0) return <Empty text="The list is empty. Add your background jobs to it:" />;

  const openLog = (id: string) => {
    setFailed(null);
    ipc.openAutomationLog(id).catch((e) => setFailed({ id, text: String(e) }));
  };
  return (
    <>
      <h2>
        {summary.map((s, i) => (
          <Fragment key={s.state}>
            {i > 0 && <span className="automations-sep"> · </span>}
            <span className={s.state}>{s.text}</span>
          </Fragment>
        ))}
      </h2>
      <ul role="list">
        {rows.map((r) => (
          <Row
            key={r.id}
            row={r}
            problem={failed?.id === r.id ? failed.text : null}
            onOpenLog={() => openLog(r.id)}
          />
        ))}
      </ul>
    </>
  );
}

interface RowProps {
  row: AutomationRow;
  problem: string | null;
  onOpenLog: () => void;
}

function Row({ row, problem, onOpenLog }: RowProps) {
  const exactly = row.successAt === null ? undefined : new Date(row.successAt * 1000).toLocaleString();
  return (
    <li className={row.state}>
      <span className="automations-state">
        <Mark state={row.state} />
        {row.label}
      </span>
      <div className="widget-text">
        <span className="widget-name">{row.title}</span>
        {row.note && <span className="automations-why">{row.note}</span>}
        <span className="widget-detail">
          {row.schedule}
          {row.hasLog && (
            <button className="text-btn" onClick={onOpenLog}>
              Open log
            </button>
          )}
        </span>
        {problem && (
          <span className="widget-detail automations-problem" role="alert">
            {problem}
          </span>
        )}
      </div>
      <div className="automations-success" title={exactly}>
        <span>{row.success}</span>
        <span className="widget-detail">last success</span>
      </div>
    </li>
  );
}

/** Each state has a shape of its own, so the color only repeats it. */
const MARKS: Record<AutomationState, string> = {
  failed: "M3.5 3.5l9 9M12.5 3.5l-9 9",
  late: "M8 1.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13M8 4.5V8l2.5 1.5",
  running: "M4.5 2.5v11l9-5.5Z",
  unknown: "M5.2 5.4a2.8 2.8 0 1 1 4 2.6C8.3 8.5 8 9 8 10M8 13.2v.1",
  ok: "M2.5 8.5l3.7 3.7 7.3-8",
  notRun: "M3 8h10",
};

function Mark({ state }: { state: AutomationState }) {
  return (
    <svg viewBox="0 0 16 16" width={14} height={14} aria-hidden="true">
      <path d={MARKS[state]} fill={state === "running" ? "currentColor" : "none"} />
    </svg>
  );
}
