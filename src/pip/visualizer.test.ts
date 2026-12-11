import { describe, expect, it } from "vitest";
import type { StepOutcome, TaskEvent, TaskMessage } from "./taskEvents";
import { advance, busy, CARRY_MS, emptyVis, FULL_CARRIES, inTrunk, lineup, receive, shelf, STREAM_BUDGET_MS, Vis } from "./visualizer";

const msg = (event: TaskEvent, task = 1): TaskMessage => ({ task, state: "WORKING", event });
const granted = (n: number, task = 1) =>
  msg({ type: "APPROVAL_GRANTED", approval: 1, steps: Array.from({ length: n }, (_, i) => ({ item: i + 1, name: `file${i + 1}.pdf` })) }, task);
const moved = (item: number, done: number, total: number): TaskMessage =>
  msg({ type: "TASK_PROGRESS", outcome: { kind: "moved", item, journal_entry: item, to_folder: "/home/a/Documents/Bills" }, done, total });
const progress = (outcome: StepOutcome, done: number, total: number) => msg({ type: "TASK_PROGRESS", outcome, done, total });

/** Feeds messages at `now`, collecting what gets passed on. */
function feed(v: Vis, ms: TaskMessage[], now: number, reduced = false) {
  const passed: TaskMessage[] = [];
  for (const m of ms) {
    const r = receive(v, m, now, reduced);
    v = r.vis;
    passed.push(...r.pass);
  }
  return { v, passed };
}

/** Runs the replay to the end, as the app's timer would. Returns the time it ended. */
function drain(v: Vis, from: number) {
  let now = from;
  const passed: TaskMessage[] = [];
  for (let i = 0; i < 10000 && (busy(v) || v.held.length); i++) {
    now = v.playing?.end ?? now;
    const r = advance(v, now);
    v = r.vis;
    passed.push(...r.pass);
  }
  return { v, now, passed };
}

describe("task visualizer", () => {
  it("only makes cards for items the engine approved", () => {
    let { v } = feed(emptyVis, [granted(2)], 0);
    expect(v.cards.map((c) => c.item)).toEqual([1, 2]);
    ({ v } = feed(v, [moved(99, 1, 2)], 0));
    expect(v.cards.map((c) => c.item)).toEqual([1, 2]);
    expect(busy(v)).toBe(false);
  });

  it("places a card only after its move is reported, and only when the replay reaches it", () => {
    let { v } = feed(emptyVis, [granted(1)], 0);
    expect(v.cards[0].status).toBe("waiting");
    ({ v } = feed(v, [moved(1, 1, 1)], 100));
    expect(inTrunk(v)?.card.item).toBe(1);
    expect(v.cards[0].status).toBe("waiting");
    v = advance(v, 100 + CARRY_MS - 1).vis;
    expect(v.cards[0].status).toBe("waiting");
    v = advance(v, 100 + CARRY_MS).vis;
    expect(v.cards[0]).toMatchObject({ status: "placed", folder: "Bills" });
    expect(v.portals).toEqual({ Bills: 1 });
  });

  it("never shows a failed or skipped step as placed", () => {
    let { v } = feed(emptyVis, [granted(2)], 0);
    ({ v } = feed(v, [progress({ kind: "failed", item: 1, reason: "It's open in another app" }, 1, 2), progress({ kind: "skipped", item: 2, reason: "Already there" }, 2, 2)], 0));
    expect(inTrunk(v)).toBeNull();
    ({ v } = drain(v, 0));
    expect(v.cards).toMatchObject([
      { status: "returned", reason: "It's open in another app" },
      { status: "skipped", reason: "Already there" },
    ]);
    expect(v.portals).toEqual({});
  });

  it("holds the success message until the replay has caught up", () => {
    let { v, passed } = feed(emptyVis, [granted(1), moved(1, 1, 1), msg({ type: "TASK_VERIFIED", verified: 1, failed: 0 }), msg({ type: "TASK_SUCCEEDED", journal_batch: 7 })], 0);
    expect(passed.map((m) => m.event.type)).toEqual(["APPROVAL_GRANTED", "TASK_PROGRESS"]);
    const r = drain(v, 0);
    expect(r.passed.map((m) => m.event.type)).toEqual(["TASK_VERIFIED", "TASK_SUCCEEDED"]);
    expect(r.v.cards[0].status).toBe("placed");
    v = r.v;
    expect(v.held).toEqual([]);
  });

  it("gives at most three full carries and bounds a 200-file replay", () => {
    let { v } = feed(emptyVis, [granted(200)], 0);
    ({ v } = feed(v, Array.from({ length: 200 }, (_, i) => moved(i + 1, i + 1, 200)), 0));
    expect(v.carries).toBe(FULL_CARRIES);
    const { v: end, now } = drain(v, 0);
    expect(end.cards.every((c) => c.status === "placed")).toBe(true);
    expect(end.portals).toEqual({ Bills: 200 });
    expect(now).toBeLessThanOrEqual(FULL_CARRIES * CARRY_MS + STREAM_BUDGET_MS);
  });

  it("uses quick fades instead of carrying with reduced motion", () => {
    let { v } = feed(emptyVis, [granted(50)], 0, true);
    ({ v } = feed(v, Array.from({ length: 50 }, (_, i) => moved(i + 1, i + 1, 50)), 0, true));
    expect(v.carries).toBe(0);
    expect(inTrunk(v)).toBeNull();
    const { now, v: end } = drain(v, 0);
    expect(end.cards.every((c) => c.status === "placed")).toBe(true);
    expect(now).toBeLessThan(1000);
  });

  it("puts unprocessed cards back when the task is cancelled mid-way", () => {
    let { v } = feed(emptyVis, [granted(3), moved(1, 1, 3), msg({ type: "TASK_CANCELLED" })], 0);
    ({ v } = drain(v, 0));
    expect(v.cards.map((c) => c.status)).toEqual(["placed", "left", "left"]);
  });

  it("carries every card back out when undo restores everything", () => {
    let { v } = feed(emptyVis, [granted(2), moved(1, 1, 2), moved(2, 2, 2)], 0);
    ({ v } = drain(v, 0));
    ({ v } = feed(v, [msg({ type: "UNDO_STARTED", journal_batch: 7 }), msg({ type: "UNDO_SUCCEEDED", restored: 2, failed: 0 })], 0));
    expect(v.cards.map((c) => c.status)).toEqual(["restored", "restored"]);
    expect(v.portals).toEqual({});
  });

  it("doesn't guess which files came back when undo was partial", () => {
    let { v } = feed(emptyVis, [granted(2), moved(1, 1, 2), moved(2, 2, 2)], 0);
    ({ v } = drain(v, 0));
    ({ v } = feed(v, [msg({ type: "UNDO_SUCCEEDED", restored: 1, failed: 1 })], 0));
    expect(v.cards.map((c) => c.status)).toEqual(["placed", "placed"]);
    expect(v.undo).toEqual({ restored: 1, failed: 1 });
  });

  it("ignores messages from other tasks and repeated results", () => {
    let { v } = feed(emptyVis, [granted(2), moved(1, 1, 2)], 0);
    ({ v } = feed(v, [moved(1, 1, 2), { ...moved(2, 1, 2), task: 5 }], 0));
    expect(v.queue.length).toBe(0);
    expect(v.carries).toBe(1);
  });

  it("shows six cards in the line and counts the rest", () => {
    const { v } = feed(emptyVis, [granted(20)], 0);
    const l = lineup(v);
    expect(l.shown.length).toBe(6);
    expect(l.more).toBe(14);
  });

  it("puts the folder on the shelf as Pip heads to it, and marks it made only when the engine says so", () => {
    let { v } = feed(emptyVis, [granted(2)], 0);
    ({ v } = feed(v, [progress({ kind: "moved", item: 1, journal_entry: 1, to_folder: "/d/Bills", new_folder: true }, 1, 2)], 0));
    expect(shelf(v)).toEqual([{ name: "Bills", count: 0, made: true, receiving: true }]);
    ({ v } = drain(v, 0));
    ({ v } = feed(v, [progress({ kind: "moved", item: 2, journal_entry: 2, to_folder: "/d/Taxes" }, 2, 2)], 0));
    expect(shelf(v)).toEqual([
      { name: "Bills", count: 1, made: true, receiving: false },
      { name: "Taxes", count: 0, made: false, receiving: true },
    ]);
  });
});
