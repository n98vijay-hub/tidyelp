import { describe, expect, it } from "vitest";
import { ASK_AGAIN_AFTER_MS, calmer, Director, direct, initialDirector, PipSettings, tick } from "./director";
import { TaskMessage, TaskState, TaskEvent } from "./taskEvents";

const loud: PipSettings = { reducedMotion: false, quiet: false, graphics: "auto" as const };

function msg(state: TaskState, event: TaskEvent, task = 1): TaskMessage {
  return { task, state, event };
}

const moved = (item: number) => ({ kind: "moved" as const, item, journal_entry: item, to_folder: "Bills" });

function play(msgs: TaskMessage[], settings = loud, start = 0): Director {
  return msgs.reduce((d, m, i) => direct(d, m, settings, start + i * 100), initialDirector());
}

const verifiedRun: TaskMessage[] = [
  msg("UNDERSTANDING", { type: "TASK_DISCOVERED", kind: "run_plan", source: "user" }),
  msg("PLANNING", { type: "TASK_UNDERSTOOD", summary: "x" }),
  msg("AWAITING_APPROVAL", { type: "APPROVAL_REQUIRED", approval: 9, steps: [{ item: 1, name: "a" }] }),
  msg("WORKING", { type: "APPROVAL_GRANTED", approval: 9, steps: [{ item: 1, name: "a" }] }),
  msg("WORKING", { type: "TASK_STARTED", total: 1 }),
  msg("VERIFYING", { type: "TASK_PROGRESS", outcome: moved(1), done: 1, total: 1 }),
  msg("VERIFYING", { type: "TASK_VERIFIED", verified: 1, failed: 0 }),
  msg("SUCCEEDED", { type: "TASK_SUCCEEDED", journal_batch: 3 }),
];

describe("Pip's behaviour director", () => {
  it("follows a verified run from thinking to celebrating", () => {
    const poses = verifiedRun.map((_, i) => play(verifiedRun.slice(0, i + 1)).pose);
    expect(poses).toEqual(["think", "think", "wait_ask", "work", "work", "verify", "verify", "celebrate"]);
  });

  it("never celebrates a success the engine didn't verify", () => {
    const skipped = verifiedRun.filter((m) => m.event.type !== "TASK_VERIFIED");
    const d = play(skipped);
    expect(d.pose).not.toBe("celebrate");
  });

  it("never celebrates without a task, whatever arrives", () => {
    const d = direct(initialDirector(), { task: null, state: null, event: { type: "PIP_IDLE" } }, loud, 0);
    expect(d.pose).toBe("idle");
  });

  it("shows failure as failure, with the engine's reason", () => {
    const d = play([...verifiedRun.slice(0, 5), msg("FAILED", { type: "TASK_FAILED", reason: "None of the steps worked" })]);
    expect(d.pose).toBe("sad");
    expect(d.line).toBe("None of the steps worked");
  });

  it("asks for approval out loud once, not every time", () => {
    const ask = msg("AWAITING_APPROVAL", { type: "APPROVAL_REQUIRED", approval: 1, steps: [{ item: 1, name: "a" }] });
    let d = direct(initialDirector(), ask, loud, 0);
    expect(d.pose).toBe("wait_ask");
    expect(d.line).not.toBeNull();
    d = direct(d, ask, loud, 60_000);
    expect(d.line).toBeNull();
    d = direct(d, ask, loud, ASK_AGAIN_AFTER_MS + 1);
    expect(d.line).not.toBeNull();
  });

  it("quiet mode keeps the body language but says nothing", () => {
    const d = play(verifiedRun, { reducedMotion: false, quiet: true, graphics: "auto" as const });
    expect(d.pose).toBe("celebrate");
    expect(d.line).toBeNull();
  });

  it("reduced motion drops the celebration jump", () => {
    const d = play(verifiedRun, { reducedMotion: true, quiet: false, graphics: "auto" as const });
    expect(d.pose).toBe("idle");
    expect(d.line).toBe("Done. I checked every file.");
    expect(calmer("celebrate", { reducedMotion: true, quiet: false, graphics: "auto" as const })).toBe("idle");
    expect(calmer("alert", { reducedMotion: true, quiet: false, graphics: "auto" as const })).toBe("observe");
    expect(calmer("work", { reducedMotion: true, quiet: false, graphics: "auto" as const })).toBe("work");
  });

  it("short poses end on their own", () => {
    const d = play(verifiedRun);
    expect(tick(d, d.until! - 1).pose).toBe("celebrate");
    expect(tick(d, d.until!).pose).toBe("idle");
  });

  it("a new download makes Pip look, not think", () => {
    const d = play([msg("OBSERVING", { type: "TASK_DISCOVERED", kind: "file_downloads", source: "watcher" })]);
    expect(d.pose).toBe("observe");
  });

  it("undo shows Pip putting things back, then the count", () => {
    const d1 = play([...verifiedRun, msg("RECOVERING", { type: "UNDO_STARTED", journal_batch: 3 })]);
    expect(d1.pose).toBe("recover");
    const d2 = direct(d1, msg("IDLE", { type: "UNDO_SUCCEEDED", restored: 2, failed: 1 }), loud, 10_000);
    expect(d2.pose).toBe("idle");
    expect(d2.line).toBe("I put back 2. 1 couldn't go back.");
  });

  it("a warning gets attention but not a task", () => {
    const d = direct(initialDirector(), { task: null, state: null, event: { type: "SYSTEM_WARNING", id: "disk", severity: "warning", message: "Your disk is almost full." } }, loud, 0);
    expect(d.pose).toBe("alert");
    expect(d.task).toBeNull();
  });
});
