import { useRef, useState, type ReactNode } from "react";
import { useClock, useConfig, useFitWindow, usePausedState, usePolled, useTheme } from "../hooks";
import { IconChevron } from "../icons";
import { ipc } from "../ipc";
import {
  dateText,
  hoursText,
  localDate,
  progress,
  stepNames,
  studyView,
  type Link,
  type StudyDay,
  type StudyPlan,
  type StudyStep,
  type StudyView,
} from "../study";
import "../styles/study.css";

type Reload = () => Promise<void>;

/** What to study today: which pages, in which order, and what is done. */
export function StudyWidget() {
  const { config } = useConfig();
  const [paused] = usePausedState();
  const { state, reload } = usePolled(ipc.getStudyPlan, 60_000, paused);
  const now = useClock(30_000);
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);
  useFitWindow(root);

  return (
    <div className="widget study" ref={root}>
      <header className="widget-head" data-tauri-drag-region>
        <span data-tauri-drag-region>Today’s study</span>
        <span data-tauri-drag-region>{dateText(localDate(now))}</span>
      </header>
      {state === null ? (
        <p className="study-say">{paused ? "Dev Cockpit is paused." : "Reading your plan…"}</p>
      ) : state.error !== null ? (
        <>
          <p className="study-say">The study plan could not be read. It will try again in a minute.</p>
          <p className="widget-detail">{state.error}</p>
        </>
      ) : state.value === null ? (
        <p className="study-say">
          No study plan yet. This widget reads study.json in the settings folder of Dev Cockpit, and
          that file is not there.
        </p>
      ) : (
        <Plan plan={state.value} now={now} reload={reload} />
      )}
    </div>
  );
}

function Plan({ plan, now, reload }: { plan: StudyPlan; now: number; reload: Reload }) {
  const { main, before, stale } = studyView(plan, now);
  return (
    <>
      {main.kind === "study" ? (
        <Today day={main.day} />
      ) : main.kind === "rest" ? (
        <>
          <h2>No study today</h2>
          {main.today && <p className="study-title">{main.today.title}</p>}
        </>
      ) : (
        <>
          <h2>No study day left</h2>
          <p className="study-title">
            {main.last ? `The last day of the plan was ${main.last}.` : "The plan has no days in it."}
          </p>
        </>
      )}
      {stale && <p className="study-stale">Plan {stale}. It may have changed.</p>}
      {before && <Before key={before.day.date} {...before} reload={reload} />}
      {main.kind === "study" && (
        <>
          <Steps steps={main.day.steps} nextId={progress(main.day.steps).nextId} reload={reload} />
          <Extras day={main.day} />
        </>
      )}
      {main.kind === "rest" && (
        <>
          {main.today && <Extras day={main.today} />}
          <section className="study-coming">
            <div className="study-when">
              <b>Next: {main.when}</b>
              <span>{hoursText(main.next)}</span>
            </div>
            <p className="study-title">{main.next.title}</p>
            <ul>
              {main.next.steps.map((s) => (
                <li key={s.id}>
                  <div className="study-step">
                    <StepText step={s} />
                  </div>
                  <Links links={s.links} />
                </li>
              ))}
            </ul>
            <Extras day={main.next} />
          </section>
        </>
      )}
    </>
  );
}

function Today({ day }: { day: StudyDay }) {
  const { done, text } = progress(day.steps);
  const total = day.steps.length;
  return (
    <>
      <h2>{day.title}</h2>
      <div className={`study-progress${done === total ? " all" : ""}`}>
        <div className="study-when">
          <span>{hoursText(day)}</span>
          <b>{text}</b>
        </div>
        <div className="study-bar" aria-hidden="true">
          <span style={{ width: `${(done / total) * 100}%` }} />
        </div>
      </div>
    </>
  );
}

/** One line about the study day before; a click lists its steps, to finish and tick them. */
function Before({ left, day, when, reload }: NonNullable<StudyView["before"]> & { reload: Reload }) {
  // Which steps were left when it was opened, so a tick can be taken back.
  const [open, setOpen] = useState<string[] | null>(null);
  if (left.length === 0 && open === null) return null;
  return (
    <section className="study-before">
      <button
        aria-expanded={open !== null}
        onClick={() => setOpen(open ? null : left.map((s) => s.id))}
      >
        <b>
          {left.length || "Nothing"} left from {when}
        </b>
        {left.length > 0 && `: ${stepNames(left)}`} <IconChevron open={open !== null} />
      </button>
      {open && <Steps steps={day.steps.filter((s) => open.includes(s.id))} nextId={null} reload={reload} />}
    </section>
  );
}

function Steps({ steps, nextId, reload }: { steps: StudyStep[]; nextId: string | null; reload: Reload }) {
  return (
    <ul>
      {steps.map((s) => (
        <Step key={s.id} step={s} next={s.id === nextId} reload={reload} />
      ))}
    </ul>
  );
}

function Step({ step, next, reload }: { step: StudyStep; next: boolean; reload: Reload }) {
  const { busy, error, run } = useAction();
  return (
    <li className={step.done ? "done" : next ? "next" : undefined}>
      <button
        className="study-step"
        role="checkbox"
        aria-checked={step.done}
        aria-busy={busy}
        onClick={() => run(() => ipc.setStudyDone(step.id, !step.done).finally(reload))}
      >
        <span className="study-check">
          {step.done && (
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="m3.5 8.5 3 3 6-7" />
            </svg>
          )}
        </span>
        <StepText step={step}>{next && <em>Next</em>}</StepText>
      </button>
      {error && <Problem>Not saved: {error}</Problem>}
      <Links links={step.links} />
    </li>
  );
}

function StepText({ step, children }: { step: StudyStep; children?: ReactNode }) {
  return (
    <>
      <span className="study-label">
        {children}
        {step.label}{" "}
      </span>
      <span className="study-text">{step.text}</span>
    </>
  );
}

function Extras({ day }: { day: StudyDay }) {
  return (
    <>
      <Links links={day.links} />
      {day.notes.length > 0 && (
        <ul className="study-notes">
          {day.notes.map((note, i) => (
            <li key={i}>{note}</li>
          ))}
        </ul>
      )}
    </>
  );
}

function Links({ links }: { links: Link[] }) {
  const { error, run } = useAction();
  if (links.length === 0) return null;
  return (
    <>
      <div className="study-links">
        {links.map((l, i) => (
          <button key={i} className="btn" title={l.url} onClick={() => run(() => ipc.openStudyLink(l.url))}>
            {l.label}
          </button>
        ))}
      </div>
      {error && <Problem>{error}</Problem>}
    </>
  );
}

function Problem({ children }: { children: ReactNode }) {
  return (
    <p className="study-problem" role="alert">
      {children}
    </p>
  );
}

/** Runs one thing at a time and keeps what went wrong until the next try. */
function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = (action: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    action()
      .catch((e) => setError(String(e)))
      .finally(() => setBusy(false));
  };
  return { busy, error, run };
}
