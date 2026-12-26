import { describe, expect, it, vi } from "vitest";

import { withConfirmation } from "./confirm";

const refuseUntilConfirmed = () =>
  vi.fn((confirmed: boolean) =>
    confirmed ? Promise.resolve() : Promise.reject("confirmation_required:PID: 7"),
  );

describe("withConfirmation", () => {
  it("runs once when no confirmation is needed", async () => {
    const run = vi.fn(() => Promise.resolve());
    const ask = vi.fn(() => true);
    expect(await withConfirmation(run, ask)).toBe(true);
    expect(run.mock.calls).toEqual([[false]]);
    expect(ask).not.toHaveBeenCalled();
  });

  it("asks with the detail and retries as confirmed", async () => {
    const run = refuseUntilConfirmed();
    const ask = vi.fn(() => true);
    expect(await withConfirmation(run, ask)).toBe(true);
    expect(ask).toHaveBeenCalledWith("PID: 7");
    expect(run.mock.calls).toEqual([[false], [true]]);
  });

  it("does nothing more when the user declines", async () => {
    const run = refuseUntilConfirmed();
    expect(await withConfirmation(run, () => false)).toBe(false);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("passes other errors on", async () => {
    await expect(withConfirmation(() => Promise.reject("boom"), () => true)).rejects.toBe("boom");
  });
});
