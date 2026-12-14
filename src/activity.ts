import type { Activity } from "./api";

export type ActivityFilter = "all" | "pip" | "you" | "held";

export const FILTERS: { id: ActivityFilter; label: string }[] = [
  { id: "all", label: "Everything" },
  { id: "pip", label: "Pip on its own" },
  { id: "you", label: "You asked" },
  { id: "held", label: "Held back" },
];

/** Which diary lines a filter shows. "Pip on its own" leaves out what Pip only noticed. */
export function filterActivity(list: Activity[], f: ActivityFilter): Activity[] {
  switch (f) {
    case "all":
      return list;
    case "pip":
      return list.filter((a) => a.actor === "pip" && a.kind !== "noticed" && a.kind !== "held");
    case "you":
      return list.filter((a) => a.actor === "you");
    case "held":
      return list.filter((a) => a.kind === "held");
  }
}

const KIND: Record<Activity["kind"], string> = {
  did: "Done",
  held: "Held back",
  would_have: "Would have done",
  asked: "Asked you",
  declined: "You said no",
  undone: "Put back",
  noticed: "Noticed",
};

export function kindLabel(a: Activity): string {
  return KIND[a.kind];
}

/** True if Pip changed anything on its own since local midnight that can still be undone. */
export function pipDidToday(list: Activity[], now = new Date()): boolean {
  const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() / 1000;
  return list.some((a) => a.actor === "pip" && a.kind === "did" && a.undoable && a.at >= midnight);
}

/** Minutes from `now` until 6 in the morning tomorrow, local time. */
export function minutesUntilTomorrow(now = new Date()): number {
  const t = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, 6, 0);
  return Math.max(1, Math.round((t.getTime() - now.getTime()) / 60000));
}

export const TIER_WORDS: Record<string, string> = {
  watch: "Only looks",
  do_and_tell: "Can do it alone if you say so",
  prepare_and_ask: "Always asks first",
  never_alone: "Asks every time, item by item",
};
