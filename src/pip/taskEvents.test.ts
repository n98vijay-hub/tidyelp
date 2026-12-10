import { describe, expect, it } from "vitest";
import { applyTaskMessage, TaskBook, TaskMessage } from "./taskEvents";

// Shaped exactly like the JSON core/src/tasks.rs sends (see its tests).
const run: TaskMessage[] = [
  { task: 1, state: "UNDERSTANDING", event: { type: "TASK_DISCOVERED", kind: "run_plan", source: "user" } },
  { task: 1, state: "WORKING", event: { type: "APPROVAL_GRANTED", approval: 2, steps: [{ item: 5, name: "a.pdf" }, { item: 6, name: "b.pdf" }] } },
  { task: 1, state: "WORKING", event: { type: "TASK_STARTED", total: 2 } },
  { task: 1, state: "WORKING", event: { type: "TASK_PROGRESS", outcome: { kind: "moved", item: 5, journal_entry: 50, to_folder: "Bills" }, done: 1, total: 2 } },
  { task: 1, state: "VERIFYING", event: { type: "TASK_PROGRESS", outcome: { kind: "failed", item: 6, reason: "changed" }, done: 2, total: 2 } },
  { task: 1, state: "VERIFYING", event: { type: "TASK_VERIFIED", verified: 1, failed: 1 } },
  { task: 1, state: "SUCCEEDED", event: { type: "TASK_SUCCEEDED", journal_batch: 9 } },
];

describe("task mirror", () => {
  it("follows the engine's states and keeps only reported outcomes", () => {
    let book: TaskBook = {};
    const states = run.map((m) => (book = applyTaskMessage(book, m))[1].state);
    expect(states).toEqual(["UNDERSTANDING", "WORKING", "WORKING", "WORKING", "VERIFYING", "VERIFYING", "SUCCEEDED"]);
    const t = book[1];
    expect(t.done).toBe(2);
    expect(t.verified).toBe(true);
    expect(t.outcomes[5].kind).toBe("moved");
    expect(t.outcomes[6].kind).toBe("failed");
  });

  it("is not verified until the engine says so", () => {
    let book: TaskBook = {};
    for (const m of run.slice(0, 5)) book = applyTaskMessage(book, m);
    expect(book[1].verified).toBe(false);
  });

  it("ignores messages that aren't about a task", () => {
    const book = applyTaskMessage({}, { task: null, state: null, event: { type: "PIP_IDLE" } });
    expect(book).toEqual({});
  });
});
