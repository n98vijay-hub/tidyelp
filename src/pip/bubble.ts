// What the desktop Pip says for each engine message. Plain words, and only
// what the engine reported: no message claims more than the event says.

import type { TaskMessage } from "./taskEvents";

const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);

export function bubbleFor(m: TaskMessage): string | null {
  const e = m.event;
  switch (e.type) {
    case "APPROVAL_REQUIRED":
      return `I have a plan for ${files(e.steps.length)}. Nothing moves until you OK it in Tidyelp.`;
    case "TASK_STARTED":
      return `Working on ${files(e.total)}…`;
    case "TASK_PROGRESS":
      return `${e.done} of ${e.total}`;
    case "TASK_VERIFIED":
      return e.failed ? `Checked: ${files(e.verified)} done, ${e.failed} couldn't be done.` : `Done and checked: ${files(e.verified)}.`;
    case "TASK_FAILED":
      return `That didn't work: ${e.reason}`;
    case "TASK_CANCELLED":
      return "Stopped.";
    case "UNDO_SUCCEEDED":
      return e.failed ? `Put back ${files(e.restored)}; ${e.failed} couldn't be put back.` : `Put back ${files(e.restored)}.`;
    case "SYSTEM_WARNING":
      return e.message;
    default:
      return null;
  }
}
