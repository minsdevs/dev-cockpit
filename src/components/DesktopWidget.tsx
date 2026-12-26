import { useEffect, useRef } from "react";
import { useConfig, usePausedState, useSnapshot, useTheme } from "../hooks";
import { ipc } from "../ipc";
import { widgetModel } from "../widget";

/** The small always-there window that sits on the desktop, under all apps. */
export function DesktopWidget() {
  const { snapshot, ready } = useSnapshot();
  const { config } = useConfig();
  const [paused] = usePausedState();
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);

  // The window is exactly as tall as its content, so it never covers desktop
  // icons with empty space.
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const report = () => {
      ipc.resizeWidget(Math.ceil(el.getBoundingClientRect().height)).catch(() => {});
    };
    const observer = new ResizeObserver(report);
    observer.observe(el);
    report();
    return () => observer.disconnect();
  }, []);

  const m = widgetModel(snapshot, paused);
  const openPanel = () => ipc.openPanel().catch(() => {});

  return (
    <div className="widget" ref={root}>
      <header className="widget-head" data-tauri-drag-region>
        <span className={`widget-status ${m.level}`} data-tauri-drag-region>
          {ready ? m.status : "Scanning…"}
        </span>
        <span className="widget-detail" data-tauri-drag-region>
          Dev Cockpit
        </span>
      </header>

      <div className="widget-body" onClick={openPanel} title="Open Dev Cockpit">
        {m.running.map((r) => {
          const web = r.ports.find((p) => p.url !== null);
          return (
            <div key={r.key} className="widget-row">
              <span className={`dot ${r.level}`} />
              <span className="widget-text">
                <span className="widget-name">{r.name}</span>
                <span className="widget-detail">
                  {r.problem && <b className={r.level}>{r.problem}</b>}
                  {[r.ports.map((p) => `:${p.port}`).join(" "), r.problem ? "" : r.detail]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              {web && (
                <button
                  className="btn"
                  title={web.url!}
                  onClick={(e) => {
                    e.stopPropagation();
                    ipc.openUrl(web.url!).catch(() => {});
                  }}
                >
                  Open
                </button>
              )}
            </div>
          );
        })}
        {m.moreRunning > 0 && <div className="widget-more">+{m.moreRunning} more running</div>}

        {m.changed.length > 0 && (
          <div className="widget-section">
            <div className="widget-label">
              To commit or push
              {m.moreChanged > 0 && <span>+{m.moreChanged} more</span>}
            </div>
            {m.changed.map((c) => (
              <div key={c.key} className="widget-change">
                <span className="widget-name">{c.name}</span>
                <span className="widget-detail">{c.detail}</span>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
