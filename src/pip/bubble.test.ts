import { describe, expect, it } from "vitest";
import { bubbleFor } from "./bubble";
import type { TaskEvent } from "./taskEvents";

const say = (event: TaskEvent) => bubbleFor({ task: 1, state: "WORKING", event });

describe("desktop Pip bubble", () => {
  it("points approvals back to the main window", () => {
    expect(say({ type: "APPROVAL_REQUIRED", approval: 1, steps: [{ item: 1, name: "a" }, { item: 2, name: "b" }] })).toMatch(/2 files.*OK it in Tidyelp/);
  });

  it("only says done after the engine checked, and admits failures", () => {
    expect(say({ type: "TASK_PROGRESS", outcome: { kind: "moved", item: 1, journal_entry: 1, to_folder: "x" }, done: 1, total: 3 })).toBe("1 of 3");
    expect(say({ type: "TASK_VERIFIED", verified: 3, failed: 0 })).toBe("Done and checked: 3 files.");
    expect(say({ type: "TASK_VERIFIED", verified: 2, failed: 1 })).toBe("Checked: 2 files done, 1 couldn't be done.");
    expect(say({ type: "TASK_SUCCEEDED", journal_batch: 4 })).toBeNull();
  });

  it("passes on the engine's reason when something fails", () => {
    expect(say({ type: "TASK_FAILED", reason: "The folder is read-only" })).toBe("That didn't work: The folder is read-only");
  });

  it("says nothing for events the user doesn't need to hear", () => {
    expect(say({ type: "PIP_IDLE" })).toBeNull();
    expect(say({ type: "TASK_DISCOVERED", kind: "run_plan", source: "user" })).toBeNull();
  });
});
