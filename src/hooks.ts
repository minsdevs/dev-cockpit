import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { ipc, onConfig, onManagedExited, onPaused, onSnapshot, onToast } from "./ipc";
import type { AiLimits, AppConfig, RecentFile, Snapshot } from "./types";
import { emptySnapshot } from "./types";

export function useSnapshot(): { snapshot: Snapshot; ready: boolean } {
  const [snapshot, setSnapshot] = useState<Snapshot>(emptySnapshot);
  const [ready, setReady] = useState(false);

  useEffect(() => {
    let alive = true;
    ipc
      .getSnapshot()
      .then((s) => {
        if (alive && s.seq > 0) {
          setSnapshot(s);
          setReady(true);
        }
      })
      .catch(() => {});
    const un = onSnapshot((s) => {
      if (!alive) return;
      setSnapshot(s);
      setReady(true);
    });
    // A covered desktop window is throttled; catch up when it shows again.
    const onVisible = () => {
      if (document.visibilityState !== "visible") return;
      ipc
        .getSnapshot()
        .then((s) => alive && s.seq > 0 && setSnapshot(s))
        .catch(() => {});
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      alive = false;
      document.removeEventListener("visibilitychange", onVisible);
      un.then((f) => f()).catch(() => {});
    };
  }, []);

  return { snapshot, ready };
}

export function useConfig(): {
  config: AppConfig | null;
  save: (next: AppConfig) => Promise<void>;
} {
  const [config, setConfig] = useState<AppConfig | null>(null);

  useEffect(() => {
    ipc.getConfig().then(setConfig).catch(() => {});
    // The tray menu, the widget and other commands change settings too. A
    // stale copy here would write the old values back on the next save.
    const un = onConfig(setConfig);
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  }, []);

  const save = useCallback(async (next: AppConfig) => {
    setConfig(next); // optimistic
    const applied = await ipc.setConfig(next);
    setConfig(applied);
  }, []);

  return { config, save };
}

export interface Toast {
  id: number;
  text: string;
}

export function useToasts(): { toasts: Toast[]; push: (text: string) => void } {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const nextId = useRef(1);

  const push = useCallback((text: string) => {
    const id = nextId.current++;
    setToasts((cur) => [...cur.slice(-2), { id, text }]);
    setTimeout(() => {
      setToasts((cur) => cur.filter((t) => t.id !== id));
    }, 4200);
  }, []);

  useEffect(() => {
    const un = onToast((msg) => push(msg));
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  }, [push]);

  return { toasts, push };
}

export function usePausedState(): [boolean, (p: boolean) => void] {
  const [paused, setPausedLocal] = useState(false);

  useEffect(() => {
    ipc.isPaused().then(setPausedLocal).catch(() => {});
    const un = onPaused(setPausedLocal);
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  }, []);

  const setPaused = useCallback((p: boolean) => {
    setPausedLocal(p);
    ipc.setPaused(p).catch(() => {});
  }, []);

  return [paused, setPaused];
}

/** Documents changed lately, newest first. Keeps the last list on an error. */
export function useRecentFiles(paused: boolean): RecentFile[] {
  const [files, setFiles] = useState<RecentFile[]>([]);
  useEffect(() => {
    if (paused) return;
    const load = () => {
      ipc.getRecentFiles().then(setFiles).catch(() => {});
    };
    load();
    const t = window.setInterval(load, 60_000);
    return () => window.clearInterval(t);
  }, [paused]);
  return files;
}

export type AiLimitsState = AiLimits | "loading" | "missing" | "failed";

/** AI plan limits, asked again every two minutes. Keeps the last numbers on an error. */
export function useAiLimits(paused: boolean): {
  state: AiLimitsState;
  busy: boolean;
  refresh: () => void;
} {
  const [state, setState] = useState<AiLimitsState>("loading");
  const [busy, setBusy] = useState(false);

  const load = useCallback(
    (fresh: boolean) =>
      ipc
        .getAiLimits(fresh)
        .then((limits) => setState(limits ?? "missing"))
        .catch(() => setState((cur) => (typeof cur === "string" ? "failed" : cur))),
    [],
  );
  const refresh = useCallback(() => {
    setBusy(true);
    load(true).finally(() => setBusy(false));
  }, [load]);

  useEffect(() => {
    if (paused) return;
    load(false);
    const t = window.setInterval(() => load(false), 120_000);
    return () => window.clearInterval(t);
  }, [paused, load]);

  return { state, busy, refresh };
}

export type Polled<T> = { value: T; error: null } | { value: null; error: string } | null;

/** Ask for something again and again. Null until the first answer. `reload` asks right away. */
export function usePolled<T>(
  load: () => Promise<T>,
  ms: number,
  paused: boolean,
): { state: Polled<T>; reload: () => Promise<void> } {
  const [state, setState] = useState<Polled<T>>(null);
  const latest = useRef(load);
  latest.current = load;
  const reload = useCallback(
    () =>
      latest
        .current()
        .then((value) => setState({ value, error: null }))
        .catch((e) => setState({ value: null, error: String(e) })),
    [],
  );
  useEffect(() => {
    if (paused) return;
    reload();
    const t = window.setInterval(reload, ms);
    // A covered desktop window is throttled; catch up when it shows again.
    const onVisible = () => {
      if (document.visibilityState === "visible") reload();
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      window.clearInterval(t);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [ms, paused, reload]);
  return { state, reload };
}

/**
 * Keep a desktop widget's window exactly as tall as its content, so it never
 * covers desktop icons with empty space.
 */
export function useFitWindow(root: RefObject<HTMLElement | null>): void {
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
  }, [root]);
}

/** Re-render periodically so relative times (uptime, "3m ago") stay fresh. */
export function useClock(ms: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), ms);
    return () => clearInterval(t);
  }, [ms]);
  return now;
}

export function useManagedExitToast(push: (t: string) => void): void {
  useEffect(() => {
    const un = onManagedExited((id) => {
      const name = id.split(":").pop() ?? id;
      push(`Process exited: ${name}`);
    });
    return () => {
      un.then((f) => f()).catch(() => {});
    };
  }, [push]);
}

export function useTheme(config: AppConfig | null) {
  useEffect(() => {
    const apply = () => {
      const pref = config?.theme ?? "system";
      const dark =
        pref === "dark" ||
        (pref === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches);
      document.documentElement.dataset.theme = dark ? "dark" : "light";
    };
    apply();
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [config?.theme]);
}
