import { describe, expect, it } from "vitest";
import { critical, step, step3 } from "./springs";

const run = (stiffness: number, damping: number, seconds: number, dt = 1 / 60) => {
  let s = { x: 0, v: 0 };
  let peak = 0;
  for (let t = 0; t < seconds; t += dt) {
    s = step(s, 1, stiffness, damping, dt);
    peak = Math.max(peak, s.x);
  }
  return { s, peak };
};

describe("springs", () => {
  it("settles on the target", () => {
    const { s } = run(120, critical(120), 2);
    expect(s.x).toBeCloseTo(1, 3);
    expect(Math.abs(s.v)).toBeLessThan(0.01);
  });

  it("overshoots a little when under-damped, like a bounce", () => {
    const { peak } = run(200, 8, 1);
    expect(peak).toBeGreaterThan(1.05);
    expect(peak).toBeLessThan(1.6);
  });

  it("doesn't overshoot when critically damped", () => {
    expect(run(120, critical(120), 2).peak).toBeLessThanOrEqual(1.0001);
  });

  it("stays stable on a long frame (a stalled tab)", () => {
    const s = step({ x: 0, v: 0 }, 1, 400, 10, 5);
    expect(Number.isFinite(s.x)).toBe(true);
    expect(Math.abs(s.x)).toBeLessThan(2);
  });

  it("works per axis in 3D", () => {
    let s = { x: [0, 0, 0] as [number, number, number], v: [0, 0, 0] as [number, number, number] };
    for (let i = 0; i < 240; i++) s = step3(s, [1, -2, 0.5], 150, critical(150), 1 / 60);
    expect(s.x[0]).toBeCloseTo(1, 2);
    expect(s.x[1]).toBeCloseTo(-2, 2);
    expect(s.x[2]).toBeCloseTo(0.5, 2);
  });
});
