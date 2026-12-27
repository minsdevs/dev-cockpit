// @vitest-environment jsdom
import { act, type ReactNode } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Automations } from "../automations";
import { ipc } from "../ipc";
import { emptySnapshot, type AppConfig } from "../types";
import { AutomationsWidget } from "./AutomationsWidget";

vi.mock("../ipc", () => {
  const listen = () => Promise.resolve(() => {});
  return {
    ipc: {
      getConfig: vi.fn(),
      getSnapshot: vi.fn(),
      isPaused: vi.fn(),
      resizeWidget: vi.fn(async () => {}),
      openPanel: vi.fn(async () => {}),
      getAutomations: vi.fn(),
      openAutomationLog: vi.fn(async () => {}),
    },
    onConfig: listen,
    onPaused: listen,
    onSnapshot: listen,
  };
});

const JOBS: Automations = {
  checkedAt: Date.now(),
  jobs: [
    {
      id: "backup",
      title: "Nightly backup",
      schedule: "Every day 02:00",
      launchd: { status: "loaded", running: false, runs: 3, lastExit: { code: 0 } },
      hasSuccessFile: false,
      lastSuccess: null,
      maxAgeHours: null,
      hasLog: true,
    },
  ],
};

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class {
    observe() {}
    disconnect() {}
  });
  vi.stubGlobal("matchMedia", () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));
  vi.mocked(ipc.getConfig).mockResolvedValue({ theme: "light" } as AppConfig);
  vi.mocked(ipc.getSnapshot).mockResolvedValue(emptySnapshot());
  vi.mocked(ipc.isPaused).mockResolvedValue(false);
  vi.mocked(ipc.getAutomations).mockResolvedValue(JOBS);
  container = document.body.appendChild(document.createElement("div"));
  root = createRoot(container);
});

afterEach(async () => {
  await act(async () => root.unmount());
  container.remove();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const render = (widget: ReactNode) => act(async () => root.render(widget));
const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const click = (text: string) =>
  act(async () => {
    const button = [...container.querySelectorAll("button")].find((b) => b.textContent === text);
    button!.click();
  });

describe("the automations widget", () => {
  it("checks the jobs every minute while it is on", async () => {
    await render(<AutomationsWidget />);
    expect(ipc.getAutomations).toHaveBeenCalledTimes(1);
    expect(container.querySelector("h2")?.textContent).toBe("1 OK");
    await wait(60_000);
    expect(ipc.getAutomations).toHaveBeenCalledTimes(2);
    await render(null);
    await wait(300_000);
    expect(ipc.getAutomations).toHaveBeenCalledTimes(2);
  });

  it("opens the log of a job by its id, and shows why it could not", async () => {
    await render(<AutomationsWidget />);
    vi.mocked(ipc.openAutomationLog).mockRejectedValueOnce("There is no log file yet.");
    await click("Open log");
    expect(ipc.openAutomationLog).toHaveBeenCalledExactlyOnceWith("backup");
    expect(container.querySelector("[role=alert]")?.textContent).toBe("There is no log file yet.");
  });

  it("explains what to do without a list, and what is wrong with a broken one", async () => {
    vi.mocked(ipc.getAutomations).mockResolvedValueOnce(null);
    await render(<AutomationsWidget />);
    expect(container.textContent).toContain("com.min0504.devcockpit/automations.json");
    vi.mocked(ipc.getAutomations).mockRejectedValueOnce("automations.json is not valid");
    await wait(60_000);
    expect(container.textContent).toContain("could not be read");
    expect(container.textContent).toContain("automations.json is not valid");
  });
});
