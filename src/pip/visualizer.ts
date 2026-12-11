// PipTaskVisualizer: file cards and folder portals for one task, replayed from
// the engine's confirmed results (docs/pip/PIP_ARCHITECTURE.md §5.3).
//
// Honesty rules this file enforces:
// - A card exists only for an item the engine approved (APPROVAL_GRANTED).
// - A card is placed only after the engine reported it moved or trashed. The
//   replay follows events; it never runs ahead of them.
// - A failed or skipped step never gets a check mark; its card goes back to the
//   line with the engine's reason.
// - Only the first few steps get a full carry; the rest stream quickly, so a
//   big plan never takes longer because of Pip.
// - "Done" messages (verified, succeeded, failed, cancelled) wait until the
//   replay has caught up, so Pip never celebrates while still carrying.

import type { StepOutcome, TaskMessage } from "./taskEvents";

export const FULL_CARRIES = 3;
export const CARRY_MS = 1600;
export const FADE_MS = 350;
/** Longest a stream of quick moves may take, however many there are. */
export const STREAM_BUDGET_MS = 1500;
export const STREAM_MAX_MS = 160;
export const STREAM_MIN_MS = 15;
/** How many cards are drawn in the line; the rest are counted. */
export const SHOWN_CARDS = 6;

export type CardStatus = "waiting" | "placed" | "returned" | "skipped" | "left" | "restored";

export type Card = {
  item: number;
  name: string;
  status: CardStatus;
  /** Folder name for a move, "Trash" for a trash step, once confirmed. */
  folder?: string;
  /** The engine's reason, for failed and skipped steps. */
  reason?: string;
};

export type Motion = "carry" | "stream" | "fade" | "return";

/** Confirmed results waiting to be shown, or being shown now. A carry holds one
 *  result; quick motions gather everything waiting into one play. */
export type Play = { steps: { item: number; outcome: StepOutcome }[]; motion: Motion; start: number; end: number };

export type Vis = {
  task: number | null;
  cards: Card[];
  /** Portal name → how many cards have been placed into it (shown, not just reported). */
  portals: Record<string, number>;
  queue: Play[];
  playing: Play | null;
  carries: number;
  /** Stream time used so far in this task. */
  streamed: number;
  /** "Done" messages held until the replay catches up. */
  held: TaskMessage[];
  /** Files put back by an undo, as the engine reported. */
  undo: { restored: number; failed: number } | null;
  /** Folders the engine reported it made for this task, in order. */
  madeFolders: string[];
};

export const emptyVis: Vis = { task: null, cards: [], portals: {}, queue: [], playing: null, carries: 0, streamed: 0, held: [], undo: null, madeFolders: [] };

const DONE_EVENTS = new Set(["TASK_VERIFIED", "TASK_SUCCEEDED", "TASK_FAILED", "TASK_CANCELLED"]);

export const busy = (v: Vis) => v.playing !== null || v.queue.length > 0;

/** Where a confirmed outcome sends its card. */
export function destination(o: StepOutcome): string | undefined {
  if (o.kind === "moved") return o.to_folder.split(/[\\/]/).filter(Boolean).pop() ?? o.to_folder;
  if (o.kind === "trashed") return "Trash";
  return undefined;
}

function motionFor(v: Vis, o: StepOutcome, reducedMotion: boolean): Motion {
  if (o.kind === "failed" || o.kind === "skipped") return "return";
  if (reducedMotion) return "fade";
  return v.carries < FULL_CARRIES ? "carry" : "stream";
}

function duration(v: Vis, p: Play): number {
  if (p.motion === "carry") return CARRY_MS;
  if (p.motion === "fade" || p.motion === "return") return FADE_MS;
  const left = Math.max(STREAM_MIN_MS, STREAM_BUDGET_MS - v.streamed);
  return Math.min(left, Math.max(STREAM_MIN_MS, STREAM_MAX_MS * p.steps.length));
}

const has = (p: Play | null, item: number) => !!p && p.steps.some((s) => s.item === item);

/** Takes in one engine message. Returns the new state and any messages the
 *  caller should pass on now (everything except held "done" messages). */
export function receive(v: Vis, m: TaskMessage, now: number, reducedMotion = false): { vis: Vis; pass: TaskMessage[] } {
  const e = m.event;
  if (m.task === null) return { vis: v, pass: [m] };

  if (e.type === "APPROVAL_GRANTED") {
    const cards = e.steps.map((s): Card => ({ item: s.item, name: s.name, status: "waiting" }));
    // A new task replaces the old board; anything the old one held goes out now.
    return { vis: { ...emptyVis, task: m.task, cards }, pass: [...v.held, m] };
  }
  if (m.task !== v.task) return { vis: v, pass: [m] };

  if (e.type === "TASK_PROGRESS") {
    const known = v.cards.some((c) => c.item === e.outcome.item);
    const already = v.queue.some((p) => has(p, e.outcome.item)) || has(v.playing, e.outcome.item) || v.cards.some((c) => c.item === e.outcome.item && c.status !== "waiting");
    if (!known || already) return { vis: v, pass: [m] };
    const motion = motionFor(v, e.outcome, reducedMotion);
    const play: Play = { steps: [{ item: e.outcome.item, outcome: e.outcome }], motion, start: 0, end: 0 };
    const made = e.outcome.kind === "moved" && e.outcome.new_folder ? destination(e.outcome) : undefined;
    const madeFolders = made && !v.madeFolders.includes(made) ? [...v.madeFolders, made] : v.madeFolders;
    const next = { ...v, queue: [...v.queue, play], carries: v.carries + (motion === "carry" ? 1 : 0), madeFolders };
    return { vis: start(next, now), pass: [m] };
  }

  if (DONE_EVENTS.has(e.type) && busy(v)) return { vis: { ...v, held: [...v.held, m] }, pass: [] };

  if (e.type === "TASK_CANCELLED") return { vis: { ...v, cards: v.cards.map(leaveIfWaiting) }, pass: [m] };

  if (e.type === "UNDO_SUCCEEDED") {
    // The engine reports a count, not which files. Only when every file came
    // back can every card honestly be shown back on the line.
    const all = e.failed === 0;
    const cards = all ? v.cards.map((c) => (c.status === "placed" ? { ...c, status: "restored" as const, folder: undefined } : c)) : v.cards;
    return { vis: { ...v, cards, portals: all ? {} : v.portals, undo: { restored: e.restored, failed: e.failed } }, pass: [m] };
  }
  return { vis: v, pass: [m] };
}

const leaveIfWaiting = (c: Card): Card => (c.status === "waiting" ? { ...c, status: "left" } : c);

/** Starts the next queued play if nothing is playing. Quick motions take
 *  every following result with the same motion along. */
function start(v: Vis, now: number): Vis {
  if (v.playing || v.queue.length === 0) return v;
  let [first, ...rest] = v.queue;
  if (first.motion !== "carry") {
    const n = rest.findIndex((p) => p.motion !== first.motion);
    const along = n === -1 ? rest : rest.slice(0, n);
    first = { ...first, steps: [...first.steps, ...along.flatMap((p) => p.steps)] };
    rest = rest.slice(along.length);
  }
  const ms = duration(v, first);
  const streamed = v.streamed + (first.motion === "stream" ? ms : 0);
  return { ...v, queue: rest, streamed, playing: { ...first, start: now, end: now + ms } };
}

/** Finishes every play whose time is up. Returns held messages to pass on once
 *  the replay has caught up. */
export function advance(v: Vis, now: number): { vis: Vis; pass: TaskMessage[] } {
  let cur = v;
  while (cur.playing && cur.playing.end <= now) {
    const done = cur.playing;
    cur = finish({ ...cur, playing: null }, done);
    // The next play starts when the last one ended, so a late timer doesn't stretch the replay.
    cur = start(cur, done.end);
  }
  if (busy(cur) || cur.held.length === 0) return { vis: cur, pass: [] };
  let after = { ...cur, held: [] };
  for (const m of cur.held) if (m.event.type === "TASK_CANCELLED") after = { ...after, cards: after.cards.map(leaveIfWaiting) };
  return { vis: after, pass: cur.held };
}

function finish(v: Vis, p: Play): Vis {
  let { cards, portals } = v;
  for (const { item, outcome: o } of p.steps) {
    const folder = destination(o);
    cards = cards.map((c): Card => {
      if (c.item !== item) return c;
      if (o.kind === "moved" || o.kind === "trashed") return { ...c, status: "placed", folder };
      return { ...c, status: o.kind === "failed" ? "returned" : "skipped", reason: o.reason };
    });
    if (folder) portals = { ...portals, [folder]: (portals[folder] ?? 0) + 1 };
  }
  return { ...v, cards, portals };
}

/** When the replay will next change, for the caller's timer. */
export const nextChange = (v: Vis): number | null => v.playing?.end ?? null;

/** How far the current play has got, 0..1. */
export function phase(v: Vis, now: number): number {
  const p = v.playing;
  if (!p) return 0;
  return Math.min(1, Math.max(0, (now - p.start) / Math.max(1, p.end - p.start)));
}

/** The cards to draw in the line, and how many more there are. */
export function lineup(v: Vis): { shown: Card[]; more: number } {
  const open = v.cards.filter((c) => c.status !== "placed" && !has(v.playing, c.item));
  return { shown: open.slice(0, SHOWN_CARDS), more: Math.max(0, open.length - SHOWN_CARDS) };
}

/** The card Pip is holding right now, if any. */
export function inTrunk(v: Vis): { card: Card; others: number } | null {
  const p = v.playing;
  if (!p || (p.motion !== "carry" && p.motion !== "stream")) return null;
  const card = v.cards.find((c) => c.item === p.steps[0].item);
  return card ? { card, others: p.steps.length - 1 } : null;
}

export type ShelfFolder = { name: string; count: number; made: boolean; receiving: boolean };
export const SHELF_SIZE = 4;

/** The folders on Pip's shelf: ones that received files, plus the one the
 *  current play is heading to, newest last. "made" only when the engine said
 *  it created that folder. */
export function shelf(v: Vis): ShelfFolder[] {
  const names = Object.keys(v.portals);
  const heading = (v.playing?.steps ?? []).map((s) => destination(s.outcome)).filter((n): n is string => !!n);
  for (const n of heading) if (!names.includes(n)) names.push(n);
  return names.slice(-SHELF_SIZE).map((name) => ({
    name,
    count: v.portals[name] ?? 0,
    made: v.madeFolders.includes(name),
    receiving: heading.includes(name),
  }));
}
