import { useRef } from "react";
import { useAiLimits, useClock, useConfig, useFitWindow, usePausedState, useTheme } from "../hooks";
import { limitsTable, type LimitCell } from "../limits";

/** How much of each AI plan is used: services down, periods across. */
export function LimitsWidget() {
  const { config } = useConfig();
  const [paused] = usePausedState();
  const { state, busy, refresh } = useAiLimits(paused);
  const now = useClock(30_000);
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);
  useFitWindow(root);

  return (
    <div className="widget limits" ref={root}>
      <header className="widget-head" data-tauri-drag-region>
        <span data-tauri-drag-region>AI limits</span>
        <button className="text-btn" onClick={refresh} disabled={busy}>
          {busy ? "Checking…" : "Refresh"}
        </button>
      </header>
      {typeof state === "string" ? (
        <p className="limits-note">{NOTES[state]}</p>
      ) : (
        <Table {...limitsTable(state, now)} />
      )}
    </div>
  );
}

const NOTES = {
  loading: "Checking your AI plans…",
  missing: "Nothing to show yet. This widget reads the command ~/.local/bin/ai-limits, which is not installed.",
  failed: "The limits could not be read. It will try again in 2 minutes.",
};

function Table({ columns, rows }: ReturnType<typeof limitsTable>) {
  if (rows.length === 0) return <p className="limits-note">No AI plan was found.</p>;
  return (
    <table className={columns.length > 2 ? "dense" : undefined}>
      <thead>
        <tr>
          <td />
          {columns.map((c) => (
            <th key={c} scope="col">
              {c}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.key} className={r.stale ? "stale" : undefined}>
            <th scope="row">
              <div className="limits-service">
                {r.icon && <img src={r.icon} alt="" />}
                <div>
                  <div className="widget-name">{r.name}</div>
                  {r.detail && <div className="widget-detail">{r.detail}</div>}
                  {r.stale && <div className="widget-detail limits-stale">{r.stale}</div>}
                </div>
              </div>
            </th>
            {r.cells.map((c, i) => (
              <td key={columns[i]}>
                {c && <Meter cell={c} showResets={r.cells.some((x) => x?.resets)} />}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** `showResets` keeps the bars of one row level when only some of them have a reset. */
function Meter({ cell, showResets }: { cell: LimitCell; showResets: boolean }) {
  const at = cell.resets && cell.resetsAt ? new Date(cell.resetsAt * 1000).toLocaleString() : null;
  return (
    <div className={`limits-cell ${cell.level}`} title={at ? `Resets ${at}` : undefined}>
      <div className="limits-value">
        <b>{cell.text}</b>
        {!cell.usedUp && " used"}
      </div>
      <div
        className="limits-bar"
        role="meter"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={cell.used}
        aria-valuetext={cell.usedUp ? cell.text : `${cell.text} used`}
      >
        {cell.used > 0 && <span style={{ width: `max(4px, ${cell.used}%)` }} />}
      </div>
      {showResets && <div className="widget-detail">{cell.resets ?? "\u00a0"}</div>}
    </div>
  );
}
