import { useRef, useState } from "react";
import {
  useClock,
  useConfig,
  useFitWindow,
  usePausedState,
  useRecentFiles,
  useSnapshot,
  useTheme,
} from "../hooks";
import { ipc } from "../ipc";
import type { RecentFile } from "../types";
import { relTime, tildify } from "../utils";
import { widgetModel, type WidgetItem } from "../widget";

/** The small always-there window that sits on the desktop, under all apps. */
export function DesktopWidget() {
  const { snapshot, ready } = useSnapshot();
  const { config } = useConfig();
  const [paused] = usePausedState();
  const files = useRecentFiles(paused);
  const now = useClock(30_000);
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);
  useFitWindow(root);

  const m = widgetModel(snapshot, paused, config?.showOtherListeners !== false);
  const openPanel = () => ipc.openPanel().catch(() => {});

  return (
    <div className="widget" ref={root}>
      <header className="widget-head" data-tauri-drag-region>
        <span data-tauri-drag-region>Dev Cockpit</span>
        <button className="text-btn" onClick={openPanel}>
          Open panel
        </button>
      </header>

      <div className="widget-columns" onClick={openPanel}>
        <section>
          <h2 className={m.level}>
            <span className={`dot ${m.level}`} />
            {ready ? m.status : "Scanning…"}
          </h2>
          {m.running.map((g) => {
            const [only] = g.items;
            if (g.items.length === 1 && only) {
              const named = only.label.toLowerCase() === g.name.toLowerCase();
              return (
                <Item key={g.key} item={only} name={g.name} label={named ? "" : only.label} />
              );
            }
            return (
              <div key={g.key} className="widget-group">
                <div className="widget-name">{g.name}</div>
                {g.items.map((i) => (
                  <Item key={i.key} item={i} label={i.label} />
                ))}
              </div>
            );
          })}
        </section>

        {m.others.length > 0 && (
          <section>
            <h2>{m.othersStatus}</h2>
            {m.others.map((o) => (
              <div key={o.name} className="widget-line">
                <span className="widget-name" title={o.name}>
                {o.name}
              </span>
                <span className="widget-detail">{o.ports.map((p) => `:${p}`).join(" ")}</span>
              </div>
            ))}
          </section>
        )}

        {files.length > 0 && (
          <section>
            <h2>Recent files</h2>
            {files.map((f) => (
              <FileRow key={f.path} file={f} now={now} />
            ))}
          </section>
        )}
      </div>
    </div>
  );
}

/** A click anywhere opens the file, except on the button that shows where it is. */
function FileRow({ file, now }: { file: RecentFile; now: number }) {
  const [problem, setProblem] = useState<string | null>(null);
  const run = (action: (path: string) => Promise<void>) => {
    setProblem(null);
    action(file.path).catch((e) => setProblem(String(e)));
  };
  return (
    <div
      className="widget-file"
      title={tildify(file.path)}
      onClick={(e) => {
        e.stopPropagation();
        run(ipc.openRecentFile);
      }}
    >
      <div className="widget-name">{file.name}</div>
      <div className="widget-detail">
        <span>{relTime(file.changedEpochSec, now)}</span>
        <button className="text-btn">Open</button>
        <button
          className="text-btn"
          onClick={(e) => {
            e.stopPropagation();
            run(ipc.revealRecentFile);
          }}
        >
          Show in Finder
        </button>
      </div>
      {problem && (
        <div className="widget-detail widget-file-problem" role="alert">
          {problem}
        </div>
      )}
    </div>
  );
}

/** One running process or container: its state, where it listens, and a way in. */
function Item({ item, name, label }: { item: WidgetItem; name?: string; label: string }) {
  const where = [label, item.ports.map((p) => `:${p}`).join(" ")].filter(Boolean).join("  ");
  return (
    <div className={name ? "widget-row" : "widget-row sub"}>
      <span className={`dot ${item.level}`} />
      <span className="widget-text">
        {name && <span className="widget-name">{name}</span>}
        <span className="widget-detail">
          {item.problem && <b className={item.level}>{item.problem}</b>}
          {where}
        </span>
      </span>
      {item.url && (
        <button
          className="btn"
          title={item.url}
          onClick={(e) => {
            e.stopPropagation();
            ipc.openUrl(item.url!).catch(() => {});
          }}
        >
          Open
        </button>
      )}
    </div>
  );
}
