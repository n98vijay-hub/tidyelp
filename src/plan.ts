// Plan preview helpers, kept apart from React so they can be tested.
import type { Plan, PlanStep } from "./api";

/** Every step starts ticked; the user unticks what they don't want. */
export function allSteps(plan: Plan): Set<number> {
  return new Set(plan.steps.map((s) => s.item_id));
}

export function toggleStep(chosen: Set<number>, id: number): Set<number> {
  const next = new Set(chosen);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return next;
}

/** Steps grouped by destination folder, folders in name order, for the preview. */
export function byFolder(steps: PlanStep[]): [string, PlanStep[]][] {
  const m = new Map<string, PlanStep[]>();
  for (const s of steps) m.set(s.folder, [...(m.get(s.folder) ?? []), s]);
  return [...m.entries()].sort(([a], [b]) => a.localeCompare(b));
}

export function runLabel(n: number): string {
  return n === 0 ? "Tick at least one step" : `Do ${n} step${n === 1 ? "" : "s"}`;
}
