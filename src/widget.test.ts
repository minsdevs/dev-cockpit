import { describe, expect, it } from "vitest";
import type { Container, GitInfo, HealthLevel, ProjectView, Service } from "./types";
import { emptySnapshot } from "./types";
import { gitChanges } from "./utils";
import { widgetModel } from "./widget";

const git = (patch: Partial<GitInfo> = {}): GitInfo => ({
  branch: "main",
  dirtyCount: 0,
  ahead: 0,
  behind: 0,
  lastCommit: null,
  ...patch,
});

const service = (level: HealthLevel | null, port: number, patch: Partial<Service> = {}): Service => ({
  id: `s${port}`,
  kind: "process",
  name: `svc-${port}`,
  framework: null,
  frameworkKey: null,
  runtime: null,
  pid: port,
  ports: [port],
  cmd: null,
  cmdFull: null,
  cwd: null,
  cpu: null,
  memBytes: null,
  startedAtMs: null,
  health: { tcp: true, httpStatus: null, level, detail: null, pagePort: port },
  managed: false,
  managedId: null,
  containerId: null,
  projectPath: null,
  startCommand: null,
  isHttp: true,
  attribution: null,
  attributionReason: null,
  parentPid: null,
  parentCommand: null,
  ...patch,
});

const container = (patch: Partial<Container> = {}): Container => ({
  id: "c1",
  name: "db-1",
  image: "postgres:17",
  state: "running",
  statusText: "Up",
  health: null,
  ports: [{ host: 5432, container: 5432, proto: "tcp" }],
  composeProject: null,
  composeService: "db",
  composeDir: null,
  cpu: null,
  memBytes: null,
  memLimitBytes: null,
  runningFor: null,
  projectPath: null,
  ...patch,
});

const project = (name: string, patch: Partial<ProjectView> = {}): ProjectView => ({
  path: `/dev/${name}`,
  name,
  active: false,
  frameworks: [],
  git: git(),
  services: [],
  containers: [],
  ports: [],
  hasCompose: false,
  composeRunning: false,
  ...patch,
});

describe("desktop widget", () => {
  it("describes unfinished git work and stays silent when there is none", () => {
    expect(gitChanges(git({ dirtyCount: 3, ahead: 2, behind: 1 }))).toEqual([
      "3 changed",
      "2 to push",
      "1 to pull",
    ]);
    expect(gitChanges(git({ ahead: 1 }))).toEqual(["1 to push"]);
    expect(gitChanges(git())).toEqual([]);
    expect(gitChanges(null)).toEqual([]);
  });

  it("puts trouble first and reports it as the status", () => {
    const model = widgetModel(
      {
        ...emptySnapshot(),
        projects: [
          project("web", { services: [service("ok", 3000)] }),
          project("api", { services: [service("ok", 4000), service("down", 4001)] }),
        ],
      },
      false,
    );
    expect(model.running.map((r) => r.name)).toEqual(["api", "web"]);
    expect([model.level, model.status]).toEqual(["down", "1 not responding"]);
    // The problem stays on the service that has it.
    expect(model.running[0]?.items.map((i) => [i.ports, i.problem])).toEqual([
      [[4000], null],
      [[4001], "Not responding"],
    ]);
  });

  it("reports an unchecked service as running, without a problem", () => {
    const model = widgetModel(
      { ...emptySnapshot(), orphanServices: [service(null, 9000)] },
      false,
    );
    expect(model.running[0]?.items).toMatchObject([{ level: "ok", problem: null }]);
    expect(model.status).toBe("1 running");
  });

  it("ignores services that are not running", () => {
    const idle = project("idle", {
      services: [service(null, 1, { kind: "startable", ports: [] })],
      containers: [container({ state: "exited" })],
    });
    const model = widgetModel({ ...emptySnapshot(), projects: [idle] }, false);
    expect(model.running).toEqual([]);
    expect(model.status).toBe("Nothing running");
  });

  it("links only ports with a web page and lists a published port once", () => {
    const model = widgetModel(
      {
        ...emptySnapshot(),
        projects: [
          project("web", {
            services: [
              service("ok", 3000),
              // Answers HTTP, but has nothing for a browser.
              service("ok", 8000, {
                health: { tcp: true, httpStatus: 426, level: "ok", detail: null },
              }),
              service("ok", 5432, { isHttp: false }),
            ],
            containers: [container()],
          }),
        ],
      },
      false,
    );
    expect(model.running[0]?.items.map((i) => [i.label, i.ports, i.url])).toEqual([
      ["svc-3000", [3000], "http://localhost:3000"],
      ["svc-8000", [8000], null],
      ["db", [5432], null],
    ]);
    expect(model.status).toBe("3 running");
  });

  it("lists everything that is open, however much there is", () => {
    const listener = (name: string, ...ports: number[]) =>
      service(null, ports[0] ?? 0, { id: `${name}${ports[0]}`, name, ports });
    const snapshot = {
      ...emptySnapshot(),
      projects: Array.from({ length: 12 }, (_, i) =>
        project(`p${i}`, { services: [service("ok", 3000 + i)] }),
      ),
      otherListeners: [
        listener("claude", 7003),
        listener("claude #812", 7001, 7002),
        listener("ControlCenter", 5000, 7000),
      ],
    };
    const model = widgetModel(snapshot, false);
    expect(model.running).toHaveLength(12);
    expect(model.others).toEqual([
      { name: "claude", ports: [7001, 7002, 7003] },
      { name: "ControlCenter", ports: [5000, 7000] },
    ]);
    expect(model.othersStatus).toBe("5 other ports open");
    expect(widgetModel(snapshot, false, false).others).toEqual([]);
  });

  it("says so when monitoring is paused", () => {
    const model = widgetModel(
      { ...emptySnapshot(), orphanServices: [service("down", 9000)] },
      true,
    );
    expect([model.level, model.status]).toEqual(["unknown", "Paused"]);
  });
});
