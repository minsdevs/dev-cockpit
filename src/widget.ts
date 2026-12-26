// What the desktop widget shows, derived from a snapshot. Pure, so the
// ordering and wording rules can be tested without a window.

import type { Container, HealthLevel, ProjectView, Service, Snapshot } from "./types";
import { containerState, gitChanges, serviceState } from "./utils";

export const MAX_RUNNING = 5;
export const MAX_CHANGED = 4;

export interface WidgetPort {
  port: number;
  /** Set only when the port is known to answer HTTP. */
  url: string | null;
}

export interface WidgetRow {
  key: string;
  name: string;
  level: HealthLevel;
  /** What is wrong, in words. Null while nothing is. */
  problem: string | null;
  detail: string;
  ports: WidgetPort[];
}

export interface WidgetModel {
  level: HealthLevel;
  status: string;
  running: WidgetRow[];
  moreRunning: number;
  changed: { key: string; name: string; detail: string }[];
  moreChanged: number;
}

const SEVERITY: Record<HealthLevel, number> = { down: 3, warn: 2, unknown: 1, ok: 0 };

function worst(levels: HealthLevel[]): HealthLevel {
  return levels.reduce<HealthLevel>((a, b) => (SEVERITY[b] > SEVERITY[a] ? b : a), "ok");
}

function row(
  key: string,
  name: string,
  detail: string,
  allServices: Service[],
  allContainers: Container[],
): WidgetRow | null {
  const services = allServices.filter((s) => s.kind !== "startable");
  const containers = allContainers.filter((c) => c.state === "running");
  if (services.length + containers.length === 0) return null;
  const ports: WidgetPort[] = [
    ...services.flatMap((s) =>
      s.ports.slice(0, 1).map((port) => ({
        port,
        url: s.isHttp ? `http://localhost:${port}` : null,
      })),
    ),
    ...containers.flatMap((c) =>
      c.ports.flatMap((p) => (p.host === null ? [] : [{ port: p.host, url: null }])).slice(0, 1),
    ),
  ];
  const states = [...services.map(serviceState), ...containers.map(containerState)];
  const level = worst(states.map((s) => s.level));
  return {
    key,
    name,
    level,
    problem: states.find((s) => s.level === level)?.problem ?? null,
    detail,
    // A container's published port is also seen as a host listener.
    ports: ports.filter((p, i) => ports.findIndex((q) => q.port === p.port) === i),
  };
}

function projectRow(p: ProjectView): WidgetRow | null {
  const detail = [p.git?.branch, ...gitChanges(p.git)].filter(Boolean).join(" · ");
  return row(p.path, p.name, detail, p.services, p.containers);
}

export function widgetModel(snapshot: Snapshot, paused: boolean): WidgetModel {
  const rows = [
    ...snapshot.projects.map(projectRow),
    ...snapshot.orphanServices.map((s) =>
      row(s.id, s.name, s.framework && s.framework !== s.name ? s.framework : "", [s], []),
    ),
    ...snapshot.unlinkedContainers.map((c) =>
      row(c.id, c.composeService ?? c.name, c.image.split("@")[0] ?? "", [], [c]),
    ),
  ].filter((r): r is WidgetRow => r !== null);
  // Trouble first; otherwise keep the panel's order.
  rows.sort((a, b) => SEVERITY[b.level] - SEVERITY[a.level]);

  const shown = new Set(rows.map((r) => r.key));
  const changed = snapshot.projects
    .filter((p) => !shown.has(p.path) && gitChanges(p.git).length > 0)
    .sort((a, b) => (b.git?.lastCommit?.epochSec ?? 0) - (a.git?.lastCommit?.epochSec ?? 0))
    .map((p) => ({ key: p.path, name: p.name, detail: gitChanges(p.git).join(" · ") }));

  const down = rows.filter((r) => r.level === "down").length;
  const warn = rows.filter((r) => r.level === "warn").length;
  const conflict = snapshot.conflicts[0];
  let level: HealthLevel = rows.length > 0 ? "ok" : "unknown";
  let status = rows.length > 0 ? `${rows.length} running` : "Nothing running";
  if (paused) {
    level = "unknown";
    status = "Paused";
  } else if (down > 0) {
    level = "down";
    status = `${down} not responding`;
  } else if (conflict) {
    level = "warn";
    status = `Port ${conflict.port} used twice`;
  } else if (warn > 0) {
    level = "warn";
    status = `${warn} with a problem`;
  }

  return {
    level,
    status,
    running: rows.slice(0, MAX_RUNNING),
    moreRunning: Math.max(0, rows.length - MAX_RUNNING),
    changed: changed.slice(0, MAX_CHANGED),
    moreChanged: Math.max(0, changed.length - MAX_CHANGED),
  };
}
