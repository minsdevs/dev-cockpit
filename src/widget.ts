// What the desktop widget shows, derived from a snapshot. Pure, so the
// ordering and wording rules can be tested without a window.

import type { Container, HealthLevel, Service, Snapshot } from "./types";
import { containerState, plural, serviceState } from "./utils";

export interface WidgetItem {
  key: string;
  label: string;
  level: HealthLevel;
  /** What is wrong, in words. Null while nothing is. */
  problem: string | null;
  ports: number[];
  /** Set only when a port is known to answer HTTP. */
  url: string | null;
}

/** A project with everything that runs in it, or one process outside a project. */
export interface WidgetGroup {
  key: string;
  name: string;
  level: HealthLevel;
  items: WidgetItem[];
}

export interface WidgetModel {
  level: HealthLevel;
  status: string;
  running: WidgetGroup[];
  /** Ports held by programs that are not dev services, one entry per program. */
  others: { name: string; ports: number[] }[];
  othersStatus: string;
}

const SEVERITY: Record<HealthLevel, number> = { down: 3, warn: 2, unknown: 1, ok: 0 };

function worst(levels: HealthLevel[]): HealthLevel {
  return levels.reduce<HealthLevel>((a, b) => (SEVERITY[b] > SEVERITY[a] ? b : a), "ok");
}

function group(
  key: string,
  name: string,
  services: Service[],
  containers: Container[],
): WidgetGroup | null {
  const boxes = containers
    .filter((c) => c.state === "running")
    .map((c) => ({
      key: c.id,
      label: c.composeService ?? c.name,
      ...pick(containerState(c)),
      ports: unique(c.ports.flatMap((p) => (p.host === null ? [] : [p.host]))),
      url: null,
    }));
  const published = new Set(boxes.flatMap((b) => b.ports));
  const processes = services
    .filter((s) => s.kind !== "startable")
    // A container's published port is also seen as a host listener.
    .filter((s) => s.ports.length === 0 || s.ports.some((port) => !published.has(port)))
    .map((s) => ({
      key: s.id,
      label: s.name,
      ...pick(serviceState(s)),
      ports: unique(s.ports),
      url: s.isHttp && s.ports.length > 0 ? `http://localhost:${s.ports[0]}` : null,
    }));
  const items = [...processes, ...boxes];
  if (items.length === 0) return null;
  return { key, name, level: worst(items.map((i) => i.level)), items };
}

function pick({ level, problem }: { level: HealthLevel; problem: string | null }) {
  return { level, problem };
}

function unique(ports: number[]): number[] {
  return [...new Set(ports)].sort((a, b) => a - b);
}

/** Several processes of one program ("claude #812", "claude #94") are one entry. */
function byProgram(listeners: Service[]): WidgetModel["others"] {
  const programs = new Map<string, number[]>();
  for (const s of listeners) {
    const name = s.name.replace(/ #\d+$/, "");
    programs.set(name, [...(programs.get(name) ?? []), ...s.ports]);
  }
  return [...programs]
    .map(([name, ports]) => ({ name, ports: unique(ports) }))
    .sort((a, b) => a.name.localeCompare(b.name));
}

/** Everything that is open is listed; nothing is cut to a maximum. */
export function widgetModel(
  snapshot: Snapshot,
  paused: boolean,
  showOthers = true,
): WidgetModel {
  const running = [
    ...snapshot.projects.map((p) => group(p.path, p.name, p.services, p.containers)),
    ...snapshot.orphanServices.map((s) => group(s.id, s.name, [s], [])),
    ...snapshot.unlinkedContainers.map((c) => group(c.id, c.composeService ?? c.name, [], [c])),
  ].filter((g): g is WidgetGroup => g !== null);
  // Trouble first; otherwise keep the panel's order.
  running.sort((a, b) => SEVERITY[b.level] - SEVERITY[a.level]);

  const others = showOthers ? byProgram(snapshot.otherListeners) : [];
  const otherPorts = others.reduce((n, o) => n + o.ports.length, 0);

  const items = running.flatMap((g) => g.items);
  const down = items.filter((i) => i.level === "down").length;
  const warn = items.filter((i) => i.level === "warn").length;
  const conflict = snapshot.conflicts[0];
  let level: HealthLevel = items.length > 0 ? "ok" : "unknown";
  let status = items.length > 0 ? `${items.length} running` : "Nothing running";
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
    running,
    others,
    othersStatus: `${plural(otherPorts, "other port")} open`,
  };
}
