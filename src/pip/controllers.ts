// The math behind Pip's living details: blinking, eye gaze and the trunk
// reaching for things. Pure functions with plain numbers, so they are tested
// without a screen, and the same code drives the stand-in and the artist model.

// ---------- blinking ----------

/** Seconds a blink takes, closing and opening. */
export const BLINK_S = 0.16;

export type BlinkState = { nextAt: number; double: boolean };

/** When the next blink starts. Real blinks aren't on a beat: 2 to 6 seconds
 *  apart, and now and then a quick double blink. `rand` returns 0..1. */
export function scheduleBlink(now: number, rand: () => number): BlinkState {
  return { nextAt: now + 2 + rand() * 4, double: rand() < 0.15 };
}

/** How closed the lids are at time `t` (0 open, 1 shut), and the state to keep. */
export function blinkAt(s: BlinkState, t: number, rand: () => number): { state: BlinkState; closed: number } {
  const since = t - s.nextAt;
  if (since < 0) return { state: s, closed: 0 };
  const length = s.double ? BLINK_S * 2 + 0.08 : BLINK_S;
  if (since > length) return { state: scheduleBlink(t, rand), closed: 0 };
  // A double blink is two blinks with a short gap.
  const local = s.double && since > BLINK_S ? since - BLINK_S - 0.08 : since;
  if (local < 0) return { state: s, closed: 0 };
  const half = BLINK_S / 2;
  return { state: s, closed: local < half ? local / half : Math.max(0, 1 - (local - half) / half) };
}

// ---------- gaze ----------

export type Vec3 = [number, number, number];

/** Eye turn needed to look from `from` to `to`, for an eye facing +Z.
 *  Yaw turns left/right, pitch up/down; both clamped so eyes stay natural. */
export function gazeAngles(from: Vec3, to: Vec3, maxYaw = 0.5, maxPitch = 0.35): { yaw: number; pitch: number } {
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const dz = to[2] - from[2];
  const yaw = Math.atan2(dx, Math.max(dz, 1e-6));
  const pitch = Math.atan2(dy, Math.hypot(dx, dz));
  const clamp = (v: number, m: number) => Math.max(-m, Math.min(m, v));
  return { yaw: clamp(yaw, maxYaw), pitch: clamp(pitch, maxPitch) };
}

// ---------- trunk reach (inverse kinematics) ----------
//
// The trunk is a chain of joints that bend in the plane in front of Pip's face.
// Angles use the same sign as three.js rotation.x on each joint: 0 hangs
// straight down, negative curls forward and up. A point is [z, y] (forward, up)
// relative to the trunk's base.

export type Point2 = [number, number];

export type Chain = { lengths: number[]; min: number[]; max: number[] };

/** Pip's stand-in trunk: 8 segments, stiffer at the base, bendier at the tip. */
export const TRUNK: Chain = {
  lengths: [0.1, 0.095, 0.09, 0.085, 0.08, 0.075, 0.07, 0.065],
  min: [-0.7, -0.7, -0.8, -0.9, -0.9, -1.0, -1.0, -1.0],
  max: [0.25, 0.25, 0.3, 0.3, 0.35, 0.35, 0.4, 0.4],
};

/** Where each joint and the tip end up for these angles. */
export function trunkPoints(angles: number[], chain: Chain): Point2[] {
  const pts: Point2[] = [[0, 0]];
  let theta = 0;
  let z = 0;
  let y = 0;
  for (let i = 0; i < chain.lengths.length; i++) {
    theta += angles[i] ?? 0;
    z += -Math.sin(theta) * chain.lengths[i];
    y += -Math.cos(theta) * chain.lengths[i];
    pts.push([z, y]);
  }
  return pts;
}

export function trunkTip(angles: number[], chain: Chain): Point2 {
  const pts = trunkPoints(angles, chain);
  return pts[pts.length - 1];
}

/** Bends the trunk so its tip reaches `target` as closely as the joint limits
 *  allow (cyclic coordinate descent). Starts from `start` so motion is smooth. */
export function reachTrunk(target: Point2, chain: Chain, start?: number[], passes = 12): number[] {
  const n = chain.lengths.length;
  const a = Array.from({ length: n }, (_, i) => clampAngle(start?.[i] ?? 0, chain, i));
  for (let pass = 0; pass < passes; pass++) {
    for (let i = n - 1; i >= 0; i--) {
      const pts = trunkPoints(a, chain);
      const joint = pts[i];
      const tip = pts[n];
      const toTip = Math.atan2(tip[0] - joint[0], tip[1] - joint[1]);
      const toTarget = Math.atan2(target[0] - joint[0], target[1] - joint[1]);
      // Turning a joint by d turns everything after it by d in this plane.
      let delta = toTarget - toTip;
      while (delta > Math.PI) delta -= 2 * Math.PI;
      while (delta < -Math.PI) delta += 2 * Math.PI;
      a[i] = clampAngle(a[i] + delta, chain, i);
    }
    const tip = trunkTip(a, chain);
    if (Math.hypot(tip[0] - target[0], tip[1] - target[1]) < 0.005) break;
  }
  return a;
}

function clampAngle(v: number, chain: Chain, i: number): number {
  return Math.max(chain.min[i], Math.min(chain.max[i], v));
}
