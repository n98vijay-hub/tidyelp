// PipBehaviorDirector: turns the engine's task messages into Pip's body
// language. Pure functions only, so every rule here is tested.
//
// The one rule: Pip shows only what the engine reported. Celebration needs a
// verified success; failures show as failures; nothing here can start work.

import { applyTaskMessage, TaskBook, TaskMessage } from "./taskEvents";
import type { Graphics } from "./power";

/** What Pip's body is doing. Each pose maps to an animation in Pip.tsx. */
export type Pose =
  | "idle"
  | "observe" // ears forward, looking at something new
  | "think" // head tilt, trunk to chin
  | "wait_ask" // looking at the user, asking permission
  | "work" // focused
  | "verify" // holding still, checking
  | "celebrate"
  | "sad" // a small, quick disappointment
  | "alert" // something needs attention; never scary
  | "recover"; // putting things back

export type PipSettings = {
  /** Fewer and calmer movements: no bouncing or celebration jumps. */
  reducedMotion: boolean;
  /** Pip doesn't speak on its own; it only answers. */
  quiet: boolean;
  /** Graphics and battery saver: automatic, always detailed, or always saving. */
  graphics: Graphics;
};

export type Director = {
  book: TaskBook;
  pose: Pose;
  /** The task the pose is about, if any. */
  task: number | null;
  /** A short line Pip may say, or null. */
  line: string | null;
  /** When (ms) a short pose like celebrate returns to idle. */
  until: number | null;
  /** Last time (ms) Pip asked for approval out loud, by task, so it doesn't nag. */
  askedAt: Record<number, number>;
};

export const ASK_AGAIN_AFTER_MS = 10 * 60 * 1000;
const SHORT_POSE_MS: Partial<Record<Pose, number>> = { celebrate: 2500, sad: 2000, alert: 4000 };

export function initialDirector(): Director {
  return { book: {}, pose: "idle", task: null, line: null, until: null, askedAt: {} };
}

function short(pose: Pose, now: number): number | null {
  const ms = SHORT_POSE_MS[pose];
  return ms === undefined ? null : now + ms;
}

/** Reacts to one engine message. `now` is in milliseconds. */
export function direct(d: Director, m: TaskMessage, settings: PipSettings, now: number): Director {
  const book = applyTaskMessage(d.book, m);
  const base = { ...d, book };
  const e = m.event;

  if (m.task === null) {
    if (e.type === "SYSTEM_WARNING") {
      return { ...base, pose: "alert", task: null, line: settings.quiet ? null : e.message, until: short("alert", now) };
    }
    return base;
  }

  const set = (pose: Pose, line: string | null = null): Director => ({
    ...base,
    pose,
    task: m.task,
    line: settings.quiet ? null : line,
    until: short(pose, now),
  });

  switch (e.type) {
    case "TASK_DISCOVERED":
      return set(e.source === "watcher" ? "observe" : "think");
    case "TASK_UNDERSTOOD":
    case "TASK_PLANNED":
      return set("think");
    case "APPROVAL_REQUIRED": {
      const last = d.askedAt[m.task];
      const speak = last === undefined || now - last >= ASK_AGAIN_AFTER_MS;
      const next = set("wait_ask", speak ? "Have a look and tell me what's OK to do." : null);
      return speak && !settings.quiet ? { ...next, askedAt: { ...d.askedAt, [m.task]: now } } : next;
    }
    case "APPROVAL_GRANTED":
    case "TASK_STARTED":
    case "TASK_PROGRESS":
      return set(m.state === "VERIFYING" ? "verify" : "work");
    case "TASK_VERIFIED":
      return set("verify");
    case "TASK_SUCCEEDED": {
      // Celebrate only what the engine verified. Without that, stay neutral.
      const verified = book[m.task]?.verified === true;
      if (!verified) return set("idle");
      return set(settings.reducedMotion ? "idle" : "celebrate", "Done. I checked every file.");
    }
    case "TASK_FAILED":
      return set("sad", e.reason);
    case "APPROVAL_REJECTED":
    case "TASK_CANCELLED":
      return set("idle");
    case "UNDO_STARTED":
      return set("recover");
    case "UNDO_SUCCEEDED":
      return set("idle", e.failed ? `I put back ${e.restored}. ${e.failed} couldn't go back.` : `I put back ${e.restored}.`);
    default:
      return base;
  }
}

/** Lets short poses (celebrate, sad, alert) end. Call on a timer. */
export function tick(d: Director, now: number): Director {
  if (d.until !== null && now >= d.until) return { ...d, pose: "idle", task: null, line: null, until: null };
  return d;
}

/** Reduced motion swaps big movements for calm ones. */
export function calmer(pose: Pose, settings: PipSettings): Pose {
  if (!settings.reducedMotion) return pose;
  if (pose === "celebrate") return "idle";
  if (pose === "alert") return "observe";
  return pose;
}

const SETTINGS_KEY = "tidyelp.pip.settings.v1";

/** Pip's display settings, kept in this window. Reduced motion follows the
 *  system setting until the user picks one. */
export function loadPipSettings(): PipSettings {
  const systemReduced = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches === true;
  try {
    const raw = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "null");
    if (raw && typeof raw === "object") {
      return {
        reducedMotion: typeof raw.reducedMotion === "boolean" ? raw.reducedMotion : systemReduced,
        quiet: raw.quiet === true,
        graphics: raw.graphics === "hd" || raw.graphics === "low" ? raw.graphics : "auto",
      };
    }
  } catch {
    /* nothing stored */
  }
  return { reducedMotion: systemReduced, quiet: false, graphics: "auto" };
}

export function savePipSettings(s: PipSettings) {
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(s));
  } catch {
    /* storage unavailable: settings last for this session */
  }
}
