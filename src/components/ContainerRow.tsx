import { useState, type CSSProperties } from "react";
import type { Container } from "../types";
import { containerState, fmtBytes, fmtCpu } from "../utils";
import { IconChevron } from "../icons";

export interface ContainerCallbacks {
  onAction: (id: string, action: "start" | "stop" | "restart") => void;
  onOpenLogs: (kind: "docker" | "managed", id: string, title: string) => void;
  onOpenUrl: (url: string) => void;
}

interface Props {
  c: Container;
  cb: ContainerCallbacks;
}

export function ContainerRow({ c, cb }: Props) {
  const [open, setOpen] = useState(false);
  const state = containerState(c);
  const running = c.state === "running";
  const name = c.composeService ?? c.name;
  const primary = c.ports.find((p) => p.host !== null) ?? null;
  const url = primary ? `http://localhost:${primary.host}` : null;
  const meta = [
    c.image.split("@")[0],
    c.cpu !== null ? `CPU ${fmtCpu(c.cpu)}` : null,
    c.memBytes !== null ? fmtBytes(c.memBytes) : null,
  ].filter(Boolean);

  return (
    <>
      <div className="svc-row clickable" onClick={() => setOpen(!open)}>
        <span className={`dot ${state.level}${state.starting ? " pulse" : ""}`} />
        <span className="monogram" style={{ "--fw": "#2496ed" } as CSSProperties}>
          {name.slice(0, 2).replace(/^./, (ch) => ch.toUpperCase())}
        </span>
        <span className="svc-text">
          <span className="svc-title">
            <span className="svc-name">{name}</span>
            {primary && (
              <span className="port" title={`container port ${primary.container}`}>
                :{primary.host}
              </span>
            )}
          </span>
          <span className="svc-meta">
            {state.problem && <b className={state.level}>{state.problem}</b>}
            {meta.join(" · ")}
          </span>
        </span>
        <span className="row-actions" onClick={(e) => e.stopPropagation()}>
          {running ? (
            <button className="btn danger" onClick={() => cb.onAction(c.id, "stop")}>
              Stop
            </button>
          ) : (
            <button className="btn" onClick={() => cb.onAction(c.id, "start")}>
              Start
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
            <button className="btn" onClick={() => cb.onOpenLogs("docker", c.id, c.name)}>
              Logs
            </button>
            {running && (
              <button className="btn" onClick={() => cb.onAction(c.id, "restart")}>
                Restart
              </button>
            )}
            {url && (
              <button className="btn" onClick={() => cb.onOpenUrl(url)}>
                Open in browser
              </button>
            )}
          </div>
          <div className="kv">
            <span className="k">name</span>
            <span className="v">{c.name}</span>
          </div>
          <div className="kv">
            <span className="k">image</span>
            <span className="v">{c.image}</span>
          </div>
          <div className="kv">
            <span className="k">status</span>
            <span className="v">{c.statusText}</span>
          </div>
          {c.ports.length > 0 && (
            <div className="kv">
              <span className="k">ports</span>
              <span className="v">
                {c.ports
                  .map((p) =>
                    p.host !== null
                      ? `${p.host}→${p.container}/${p.proto}`
                      : `${p.container}/${p.proto}`,
                  )
                  .join(", ")}
              </span>
            </div>
          )}
          {c.composeProject && (
            <div className="kv">
              <span className="k">compose</span>
              <span className="v">
                {c.composeProject}
                {c.composeService ? ` / ${c.composeService}` : ""}
              </span>
            </div>
          )}
          <div className="kv">
            <span className="k">id</span>
            <span className="v">{c.id.slice(0, 12)}</span>
          </div>
        </div>
      )}
    </>
  );
}
