// Spring physics for Pip's secondary motion: ears, tail, the carried paper,
// folder flaps. A spring pulls toward a target and a damper slows it, so
// parts lag behind, overshoot a little and settle, the way things with weight do.

export type Spring = { x: number; v: number };

/** Advances a spring one step. `stiffness` pulls toward the target, `damping`
 *  resists speed. Stable for the frame times Pip runs at (dt is capped). */
export function step(s: Spring, target: number, stiffness: number, damping: number, dt: number): Spring {
  const h = Math.min(Math.max(dt, 0), 1 / 30);
  const v = s.v + (stiffness * (target - s.x) - damping * s.v) * h;
  return { x: s.x + v * h, v };
}

/** Damping that just stops overshoot for a given stiffness. Less than this bounces. */
export const critical = (stiffness: number) => 2 * Math.sqrt(stiffness);

export type Spring3 = { x: [number, number, number]; v: [number, number, number] };

export function step3(s: Spring3, target: [number, number, number], stiffness: number, damping: number, dt: number): Spring3 {
  const out: Spring3 = { x: [0, 0, 0], v: [0, 0, 0] };
  for (let i = 0; i < 3; i++) {
    const r = step({ x: s.x[i], v: s.v[i] }, target[i], stiffness, damping, dt);
    out.x[i] = r.x;
    out.v[i] = r.v;
  }
  return out;
}
