// PipGestureLibrary: named gestures as keyframes over a 0..1 phase. Each
// keyframe says where the body turns and where the trunk tip reaches, in the
// same terms as the poses in Pip.tsx. Pure, so the shapes are tested.
//
// Layout on the stage: the waiting cards sit on the left of the stage (a
// negative turn), the folder portals on the right (a positive turn).

import type { Motion } from "./visualizer";

export type GestureFrame = {
  turnY: number;
  leanX: number;
  reachZ: number;
  reachY: number;
  /** Where the eyes look: the card line, the portals, or the user. */
  look: "cards" | "portals" | "user";
  /** True while the trunk holds the card. */
  holding: boolean;
};

type Key = [at: number, frame: GestureFrame];

export const CARDS = -0.85;
export const PORTALS = 0.85;

/** Glance at the inbox, pull the trunk back (anticipation), reach and grip,
 *  lift with a little head dip, swing across in an arc, place it in the
 *  folder, then settle back (follow-through). */
const CARRY: Key[] = [
  [0, { turnY: 0, leanX: 0.02, reachZ: 0.2, reachY: -0.5, look: "cards", holding: false }],
  [0.1, { turnY: CARDS * 0.35, leanX: -0.03, reachZ: 0.12, reachY: -0.3, look: "cards", holding: false }],
  [0.27, { turnY: CARDS, leanX: 0.14, reachZ: 0.6, reachY: -0.55, look: "cards", holding: false }],
  [0.35, { turnY: CARDS, leanX: 0.12, reachZ: 0.52, reachY: -0.5, look: "cards", holding: true }],
  [0.45, { turnY: CARDS * 0.6, leanX: 0.06, reachZ: 0.4, reachY: -0.12, look: "portals", holding: true }],
  [0.6, { turnY: 0, leanX: 0, reachZ: 0.38, reachY: 0.02, look: "portals", holding: true }],
  [0.8, { turnY: PORTALS, leanX: 0.13, reachZ: 0.6, reachY: -0.42, look: "portals", holding: true }],
  [0.87, { turnY: PORTALS, leanX: 0.12, reachZ: 0.56, reachY: -0.5, look: "portals", holding: false }],
  [1, { turnY: PORTALS * 0.3, leanX: 0.02, reachZ: 0.25, reachY: -0.5, look: "user", holding: false }],
];

/** Many quick moves: Pip faces the portals and sweeps the trunk. */
const STREAM: Key[] = [
  [0, { turnY: 0.5, leanX: 0.06, reachZ: 0.5, reachY: -0.35, look: "portals", holding: true }],
  [0.5, { turnY: 0.6, leanX: 0.08, reachZ: 0.55, reachY: -0.45, look: "portals", holding: true }],
  [1, { turnY: 0.5, leanX: 0.06, reachZ: 0.5, reachY: -0.35, look: "portals", holding: false }],
];

/** A step that failed or was skipped: Pip looks back at the card line. */
const RETURN: Key[] = [
  [0, { turnY: -0.3, leanX: 0.06, reachZ: 0.3, reachY: -0.55, look: "cards", holding: false }],
  [1, { turnY: -0.3, leanX: 0.06, reachZ: 0.3, reachY: -0.55, look: "cards", holding: false }],
];

const LIBRARY: Partial<Record<Motion, Key[]>> = { carry: CARRY, stream: STREAM, return: RETURN };

const ease = (x: number) => x * x * (3 - 2 * x);

/** The gesture's frame at a phase, or null when the motion has no gesture (fades). */
export function gestureAt(motion: Motion, phase: number): GestureFrame | null {
  const keys = LIBRARY[motion];
  if (!keys) return null;
  const p = Math.min(1, Math.max(0, phase));
  let i = 0;
  while (i < keys.length - 2 && p > keys[i + 1][0]) i++;
  const [a, fa] = keys[i];
  const [b, fb] = keys[i + 1];
  const k = ease(b === a ? 1 : Math.min(1, Math.max(0, (p - a) / (b - a))));
  const mix = (x: number, y: number) => x + (y - x) * k;
  return {
    turnY: mix(fa.turnY, fb.turnY),
    leanX: mix(fa.leanX, fb.leanX),
    reachZ: mix(fa.reachZ, fb.reachZ),
    reachY: mix(fa.reachY, fb.reachY),
    // The eyes lead: they move to the next target early, before the body turns.
    look: k < 0.15 ? fa.look : fb.look,
    holding: k < 0.5 ? fa.holding : fb.holding,
  };
}
