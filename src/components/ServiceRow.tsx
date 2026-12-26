import { useState, type CSSProperties } from "react";
import type { Service } from "../types";
import {
  fmtBytes,
  fmtCpu,
  fmtUptime,
  frameworkColor,
  monogram,
  serviceState,
  tildify,
} from "../utils";
import { IconChevron } from "../icons";

export interface ServiceCallbacks {
  onStop: (pid: number, force?: boolean, confirmed?: boolean) => void;
  onStart: (projectPath: string, serviceName: string) => void;
  onRestart: (svc: Service) => void;
  onOpenLogs: (kind: "docker" | "managed", id: string, title: string) => void;
  onOpenUrl: (url: string) => void;
  onOpenPath: (path: string, target: "terminal" | "editor" | "finder") => void;
  onEditCommand: (svc: Service) => void;
}

interface Props {
  svc: Service;
  now: number;
  cb: ServiceCallbacks;
}

export function ServiceRow({ svc, now, cb }: Props) {
  const [open, setOpen] = useState(false);
  const badge = (
    <span
      className="monogram"
      style={{ "--fw": frameworkColor(svc.frameworkKey) } as CSSProperties}
    >
      {monogram(svc.frameworkKey, svc.name)}
    </span>
  );

  if (svc.kind === "startable") {
    return (
      <div className="svc-row">
        {badge}
        <span className="svc-text">
          <span className="svc-name">{svc.name}</span>
          <span className="svc-meta mono">{svc.startCommand}</span>
        </span>
        <button className="text-btn" onClick={() => cb.onEditCommand(svc)}>
          Edit
        </button>
        <button
          className="btn"
          title={`Run: ${svc.startCommand ?? ""}`}
          onClick={() => svc.projectPath && cb.onStart(svc.projectPath, svc.name)}
        >
          Start
        </button>
      </div>
    );
  }

  const state = serviceState(svc);
  const port = svc.ports[0] ?? null;
  const httpUrl = svc.isHttp && port !== null ? `http://localhost:${port}` : null;
  // Next to a problem, usage numbers are noise; they stay in the details.
  const meta = [
    svc.cpu !== null && !state.problem ? `CPU ${fmtCpu(svc.cpu)}` : null,
    svc.memBytes !== null && !state.problem ? fmtBytes(svc.memBytes) : null,
    svc.startedAtMs ? `up ${fmtUptime(svc.startedAtMs, now)}` : null,
    svc.framework !== svc.name ? svc.framework : null,
  ].filter(Boolean);

  return (
    <>
      <div className="svc-row clickable" onClick={() => setOpen(!open)}>
        <span className={`dot ${state.level}${state.starting ? " pulse" : ""}`} />
        {badge}
        <span className="svc-text">
          <span className="svc-title">
            <span className="svc-name">{svc.name}</span>
            {port !== null && (
              <span className="port" title={svc.ports.join(", ")}>
                :{port}
                {svc.ports.length > 1 ? ` +${svc.ports.length - 1}` : ""}
              </span>
            )}
          </span>
          <span className="svc-meta">
            {state.problem && <b className={state.level}>{state.problem}</b>}
            {meta.join(" · ")}
          </span>
        </span>
        <span className="row-actions" onClick={(e) => e.stopPropagation()}>
          {httpUrl && (
            <button className="btn" title={httpUrl} onClick={() => cb.onOpenUrl(httpUrl)}>
              Open
            </button>
          )}
          {svc.pid !== null && (
            <button className="btn danger" onClick={() => cb.onStop(svc.pid!)}>
              Stop
            </button>
          )}
        </span>
        <span className="row-chevron" title={open ? "Hide details" : "Show details"}>
          <IconChevron size={10} open={open} />
        </span>
      </div>
      {open && (
        <div className="svc-detail">
          <div className="detail-actions">
            {svc.managed && svc.managedId && (
              <button
                className="btn"
                onClick={() => cb.onOpenLogs("managed", svc.managedId!, svc.name)}
              >
                Logs
              </button>
            )}
            {svc.startCommand && (
              <button className="btn" onClick={() => cb.onRestart(svc)}>
                Restart
              </button>
            )}
            {svc.cwd && (
              <button className="btn" onClick={() => cb.onOpenPath(svc.cwd!, "terminal")}>
                Terminal
              </button>
            )}
            {svc.cwd && (
              <button className="btn" onClick={() => cb.onOpenPath(svc.cwd!, "editor")}>
                Editor
              </button>
            )}
            {svc.startCommand && (
              <button className="btn" onClick={() => cb.onEditCommand(svc)}>
                Edit command
              </button>
            )}
            {svc.pid !== null && (
              <button className="btn danger" onClick={() => cb.onStop(svc.pid!, true)}>
                Force kill
              </button>
            )}
          </div>
          {svc.cmdFull && (
            <div className="kv">
              <span className="k">cmd</span>
              <span className="v">{svc.cmdFull}</span>
            </div>
          )}
          {svc.cwd && (
            <div className="kv">
              <span className="k">cwd</span>
              <span className="v">{tildify(svc.cwd)}</span>
            </div>
          )}
          <div className="kv">
            <span className="k">pid</span>
            <span className="v">
              {svc.pid ?? "–"}
              {svc.runtime ? ` · ${svc.runtime}` : ""}
              {svc.managed ? " · managed by Dev Cockpit" : ""}
            </span>
          </div>
          {svc.ports.length > 0 && (
            <div className="kv">
              <span className="k">ports</span>
              <span className="v">{svc.ports.join(", ")}</span>
            </div>
          )}
          {(svc.cpu !== null || svc.memBytes !== null) && (
            <div className="kv">
              <span className="k">usage</span>
              <span className="v">
                {[
                  svc.cpu !== null ? `CPU ${fmtCpu(svc.cpu)}` : null,
                  svc.memBytes !== null ? fmtBytes(svc.memBytes) : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </div>
          )}
          {svc.health.level === null || svc.health.level === "unknown" ? (
            <div className="kv">
              <span className="k">health</span>
              <span className="v">Not checked. The process is running.</span>
            </div>
          ) : (
            <div className="kv">
              <span className="k">health</span>
              <span className="v">
                {svc.health.checkMethod && <span className="health-method">[{svc.health.checkMethod}]</span>}
                {" "}
                {svc.health.detail ?? (svc.health.tcp === true ? "tcp ok" : svc.health.level)}
                {svc.health.httpStatus != null ? ` · HTTP ${svc.health.httpStatus}` : ""}
                {(svc.health.consecutiveFailures ?? 0) > 2 && (
                  <span className="health-backoff"> (backoff: {svc.health.consecutiveFailures} failures)</span>
                )}
              </span>
            </div>
          )}
          {svc.attribution && (
            <div className="kv">
              <span className="k">attribution</span>
              <span className="v">
                <span className={`attr-badge attr-${svc.attribution}`}>{svc.attribution}</span>
                {svc.attributionReason && ` — ${svc.attributionReason}`}
              </span>
            </div>
          )}
          {svc.parentPid != null && (
            <div className="kv">
              <span className="k">parent</span>
              <span className="v">
                {svc.parentCommand ?? "unknown"} (pid {svc.parentPid})
              </span>
            </div>
          )}
        </div>
      )}
    </>
  );
}
