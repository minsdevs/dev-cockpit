import { describe, expect, it } from "vitest";
import { dueOf, todoView, type TodoItem } from "./todo";

/** Sunday afternoon, a few days before the year ends. Local time, like the list. */
const NOW = new Date(2026, 11, 27, 14, 30).getTime();

const item = (id: string, due: string | null = null, done = false): TodoItem => ({
  id,
  title: `Task ${id}`,
  due,
  detail: "",
  links: [],
  done,
});
const due = (text: string, now = NOW) => {
  const { label, date, level } = dueOf(text, now);
  return [label, date, level];
};
const ids = (rows: { item: TodoItem }[]) => rows.map((r) => r.item.id);

describe("a due date", () => {
  it("names today and tomorrow, and counts the days after", () => {
    expect(due("2026-12-27")).toEqual(["Today", "Sun, Dec 27", "warn"]);
    expect(due("2026-12-28")).toEqual(["Tomorrow", "Mon, Dec 28", "warn"]);
    expect(due("2026-12-29")).toEqual(["2 days", "Tue, Dec 29", "warn"]);
    expect(due("2026-12-30")).toEqual(["3 days", "Wed, Dec 30", "warn"]);
    expect(due("2026-12-31")).toEqual(["4 days", "Thu, Dec 31", "ok"]);
  });

  it("counts on into the next year", () => {
    expect(due("2027-01-01")).toEqual(["5 days", "Fri, Jan 1", "ok"]);
    expect(due("2027-01-15")).toEqual(["19 days", "Fri, Jan 15", "ok"]);
    const newYear = new Date(2027, 0, 1, 0, 5).getTime();
    expect(due("2026-12-31", newYear)).toEqual(["1 day late", "Thu, Dec 31", "down"]);
  });

  it("shows a time once, beside the day it belongs to", () => {
    expect(due("2026-12-27T18:00")).toEqual(["Today 18:00", "Sun, Dec 27", "warn"]);
    expect(due("2026-12-28T09:00")).toEqual(["Tomorrow 09:00", "Mon, Dec 28", "warn"]);
    expect(due("2027-01-15T18:00")).toEqual(["19 days", "Fri, Jan 15 18:00", "ok"]);
  });

  it("goes by the calendar, not by 24 hours", () => {
    const lateEvening = new Date(2026, 11, 27, 23, 59).getTime();
    expect(due("2026-12-28T00:30", lateEvening)[0]).toBe("Tomorrow 00:30");
    expect(due("2026-12-27", lateEvening)[0]).toBe("Today");
    expect(due("2026-12-27", lateEvening + 60_000)[0]).toBe("1 day late");
    expect(due("2026-12-27T23:00", lateEvening + 3_600_000)[0]).toBe("1 day late");
  });

  it("says how late it is, in hours on the same day", () => {
    expect(due("2026-12-24")).toEqual(["3 days late", "Thu, Dec 24", "down"]);
    expect(due("2026-12-26T18:00")).toEqual(["1 day late", "Sat, Dec 26 18:00", "down"]);
    expect(due("2026-12-27T14:30")).toEqual(["Today 14:30", "Sun, Dec 27", "warn"]);
    expect(due("2026-12-27T14:29")).toEqual(["1 minute late", "Sun, Dec 27 14:29", "down"]);
    expect(due("2026-12-27T12:00")).toEqual(["2 hours late", "Sun, Dec 27 12:00", "down"]);
  });

  it("is shown as written when it is not a date", () => {
    for (const text of ["next week", "2027-02-30", "2027-01-15T25:00"]) {
      expect(due(text)).toEqual([text, "", "ok"]);
    }
  });
});

describe("the to-do list", () => {
  it("puts late first, then by date, and keeps what has no date apart", () => {
    const view = todoView(
      [
        item("free"),
        item("odd", "next week"),
        item("jan", "2027-01-15"),
        item("today", "2026-12-27"),
        item("late", "2026-12-26"),
        item("tonight", "2026-12-27T18:00"),
        item("later", "2026-12-20"),
        item("ticked", "2026-12-20", true),
        item("free too"),
      ],
      NOW,
    );
    expect(ids(view.dated)).toEqual(["later", "late", "tonight", "today", "jan", "odd"]);
    expect(ids(view.anyTime)).toEqual(["free", "free too"]);
    expect(view.done.map((i) => i.id)).toEqual(["ticked"]);
    expect([view.headline, view.late, view.next]).toEqual(["8 to do", "2 late", "next: today 18:00"]);
  });

  it("keeps the order of the list for the same day", () => {
    const same = ["b", "a", "c"].map((id) => item(id, "2027-01-15"));
    expect(ids(todoView(same, NOW).dated)).toEqual(["b", "a", "c"]);
  });

  it("names the next date only while one is ahead", () => {
    const head = (...items: TodoItem[]) => {
      const { headline, late, next } = todoView(items, NOW);
      return [headline, late, next];
    };
    expect(head(item("a", "2027-01-15"), item("b"))).toEqual(["2 to do", null, "next: Jan 15"]);
    expect(head(item("a", "2026-12-28"))).toEqual(["1 to do", null, "next: tomorrow"]);
    expect(head(item("a", "2026-12-20"))).toEqual(["1 to do", "1 late", null]);
    expect(head(item("a"), item("b", "soon"))).toEqual(["2 to do", null, null]);
    expect(head(item("a", "2026-12-20", true))).toEqual(["Nothing left", null, null]);
    expect(head()).toEqual(["Nothing left", null, null]);
  });
});
