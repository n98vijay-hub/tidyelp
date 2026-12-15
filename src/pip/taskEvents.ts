// Pip's view of the engine's tasks. The Rust engine sends one `pip://task`
// message per change (see core/src/tasks.rs). This file only mirrors those
// messages; it never decides that something happened.

import { listen } from "@tauri-apps/api/event";

export type TaskState =
  | "IDLE" | "OBSERVING" | "UNDERSTANDING" | "PLANNING" | "AWAITING_APPROVAL"
  | "WORKING" | "VERIFYING" | "SUCCEEDED" | "FAILED" | "CANCELLED" | "RECOVERING";

export type StepRef = { item: number; name: string };

export type StepOutcome =
  | { kind: "moved"; item: number; journal_entry: number; to_folder: string; new_folder?: boolean }
  | { kind: "trashed"; item: number; journal_entry: number }
  | { kind: "skipped"; item: number; reason: string }
  | { kind: "failed"; item: number; reason: string };

export type TaskEvent =
  | { type: "TASK_DISCOVERED"; kind: string; source: "user" | "watcher" | "schedule" | "autopilot" }
  | { type: "TASK_UNDERSTOOD"; summary: string }
  | { type: "TASK_PLANNED"; steps: StepRef[] }
  | { type: "APPROVAL_REQUIRED"; approval: number; steps: StepRef[] }
  | { type: "APPROVAL_GRANTED"; approval: number; steps: StepRef[] }
  | { type: "APPROVAL_REJECTED"; approval: number }
  | { type: "TASK_STARTED"; total: number }
  | { type: "TASK_PROGRESS"; outcome: StepOutcome; done: number; total: number }
  | { type: "TASK_VERIFIED"; verified: number; failed: number }
  | { type: "TASK_SUCCEEDED"; journal_batch: number | null }
  | { type: "TASK_FAILED"; reason: string }
  | { type: "TASK_CANCELLED" }
  | { type: "UNDO_STARTED"; journal_batch: number }
  | { type: "UNDO_SUCCEEDED"; restored: number; failed: number }
  | { type: "SYSTEM_WARNING"; id: string; severity: "info" | "warning"; message: string }
  | { type: "USER_INTERACTION"; kind: "clicked" | "dragged" | "dismissed" }
  | { type: "PIP_IDLE" };

export type TaskMessage = { task: number | null; state: TaskState | null; event: TaskEvent };

export type TaskView = {
  id: number;
  state: TaskState;
  done: number;
  total: number;
  /** Results reported by the engine, by item. Only these may be shown as done. */
  outcomes: Record<number, StepOutcome>;
  verified: boolean;
};

export type TaskBook = Record<number, TaskView>;

/** Applies one engine message to the local mirror. Pure, for tests. */
export function applyTaskMessage(book: TaskBook, m: TaskMessage): TaskBook {
  if (m.task === null || m.state === null) return book;
  const prev = book[m.task] ?? { id: m.task, state: m.state, done: 0, total: 0, outcomes: {}, verified: false };
  const next: TaskView = { ...prev, state: m.state };
  const e = m.event;
  if (e.type === "TASK_STARTED") next.total = e.total;
  if (e.type === "TASK_PROGRESS") {
    next.done = e.done;
    next.total = e.total;
    next.outcomes = { ...prev.outcomes, [e.outcome.item]: e.outcome };
  }
  if (e.type === "TASK_VERIFIED") next.verified = true;
  return { ...book, [m.task]: next };
}

/** Calls back for each task message from the engine. Returns a function that stops listening. */
export function onTaskMessage(cb: (m: TaskMessage) => void): Promise<() => void> {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return Promise.resolve(() => {});
  return listen<TaskMessage>("pip://task", (e) => cb(e.payload));
}
