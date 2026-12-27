import { afterEach, describe, expect, it, vi } from "vitest";
import {
  dateText,
  hoursText,
  localDate,
  progress,
  stepNames,
  studyView,
  type StudyDay,
  type StudyPlan,
  type StudyStep,
} from "./study";

const at = (day: number, hour = 12, minute = 0) => new Date(2026, 11, day, hour, minute).getTime();

const step = (id: string, done = false): StudyStep => ({
  id,
  label: id,
  text: "",
  links: [],
  done,
});
const day = (date: string, steps: StudyStep[] = [step(`${date}/a`)]): StudyDay => ({
  date,
  start: "14:00",
  end: "22:00",
  title: date,
  steps,
  links: [],
  notes: [],
});
const plan = (days: StudyDay[], syncedAt: number | null = null): StudyPlan => ({ syncedAt, days });

const [MON, TUE, THU] = [day("2026-12-28"), day("2026-12-29"), day("2026-12-31")];

describe("study widget", () => {
  afterEach(() => void vi.unstubAllEnvs());

  it("moves on to the next day at midnight, local time", () => {
    for (const zone of ["Asia/Seoul", "America/Los_Angeles", "UTC"]) {
      vi.stubEnv("TZ", zone);
      expect(localDate(at(28, 0, 0))).toBe("2026-12-28");
      expect(studyView(plan([MON, TUE]), at(28, 23, 59)).main).toEqual({ kind: "study", day: MON });
      expect(studyView(plan([MON, TUE]), at(29, 0, 0)).main).toEqual({ kind: "study", day: TUE });
      expect(dateText("2026-12-28")).toBe("Mon, Dec 28");
    }
  });

  it("shows the next study day on a rest day", () => {
    expect(studyView(plan([THU, MON, TUE]), at(30)).main).toEqual({
      kind: "rest",
      today: null,
      next: THU,
      when: "tomorrow, Thu, Dec 31",
    });
    expect(studyView(plan([MON]), at(20)).main).toMatchObject({ next: MON, when: "Mon, Dec 28" });
  });

  it("treats a day without steps as a rest day and keeps what it says", () => {
    const off = day("2026-12-30", []);
    expect(studyView(plan([TUE, off, THU]), at(30)).main).toMatchObject({
      kind: "rest",
      today: off,
      next: THU,
    });
    expect(studyView(plan([TUE, off, THU]), at(29)).main).toEqual({ kind: "study", day: TUE });
  });

  it("says when the plan has no study day left", () => {
    expect(studyView(plan([MON, TUE]), at(30)).main).toEqual({ kind: "over", last: "Tue, Dec 29" });
    expect(studyView(plan([]), at(30)).main).toEqual({ kind: "over", last: null });
  });

  it("names what is left from the study day before", () => {
    const mon = day("2026-12-28", [step("a", true), step("b"), step("c")]);
    const before = (now: number, days = [mon, TUE, THU]) => studyView(plan(days), now).before;
    expect(before(at(28))).toBeNull();
    expect(before(at(29))).toMatchObject({ when: "yesterday", left: [step("b"), step("c")] });
    // Rest days between do not hide it, but it is no longer yesterday's.
    expect(before(at(30), [mon, THU])).toMatchObject({ when: "Mon, Dec 28" });
    // Only the last study day counts, not every day before it.
    expect(before(at(31))).toMatchObject({ day: TUE, when: "Tue, Dec 29" });
  });

  it("crosses a year and a clock change by the calendar", () => {
    const eve = plan([THU, day("2027-01-01")]);
    expect(studyView(eve, new Date(2027, 0, 1, 0, 5).getTime()).before?.when).toBe("yesterday");
    vi.stubEnv("TZ", "America/New_York"); // 2027-03-14 has 23 hours
    const spring = plan([day("2027-03-14"), day("2027-03-15")]);
    expect(studyView(spring, new Date(2027, 2, 15, 0, 30).getTime()).before?.when).toBe("yesterday");
  });

  it("says how old the plan is after 36 hours", () => {
    const stale = (hours: number) => studyView(plan([MON], at(28) / 1000 - hours * 3600), at(28)).stale;
    expect(stale(36)).toBeNull();
    expect(stale(37)).toBe("as of 1d ago");
    expect(stale(72)).toBe("as of 3d ago");
    expect(studyView(plan([MON], null), at(28)).stale).toBeNull();
  });

  it("counts the steps and points at the first one not done", () => {
    expect(progress([step("a", true), step("b"), step("c", true), step("d")])).toEqual({
      done: 2,
      text: "2 of 4 done",
      nextId: "b",
    });
    expect(progress([step("a", true), step("b", true)])).toMatchObject({
      text: "All 2 done",
      nextId: null,
    });
  });

  it("writes hours and names", () => {
    expect(hoursText({ start: "14:00", end: "22:00" })).toBe("14:00–22:00");
    expect(hoursText({ start: "14:00", end: null })).toBe("from 14:00");
    expect(hoursText({ start: null, end: "22:00" })).toBe("until 22:00");
    expect(hoursText({ start: null, end: null })).toBe("");
    expect(stepNames([step("Book"), step("Quiz"), step("Book")])).toBe("Book, Quiz");
  });
});
