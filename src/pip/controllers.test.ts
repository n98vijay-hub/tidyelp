import { describe, expect, it } from "vitest";
import { blinkAt, BLINK_S, gazeAngles, reachTrunk, scheduleBlink, TRUNK, trunkTip } from "./controllers";

function seeded(seed: number) {
  let s = seed;
  return () => ((s = (s * 16807) % 2147483647) - 1) / 2147483646;
}

describe("blinking", () => {
  it("never blinks on a fixed beat", () => {
    const rand = seeded(7);
    let s = scheduleBlink(0, rand);
    const starts: number[] = [];
    for (let t = 0; t < 120; t += 0.01) {
      const before = s.nextAt;
      s = blinkAt(s, t, rand).state;
      if (s.nextAt !== before) starts.push(before);
    }
    const gaps = starts.slice(1).map((v, i) => v - starts[i]);
    expect(gaps.length).toBeGreaterThan(15);
    expect(new Set(gaps.map((g) => g.toFixed(1))).size).toBeGreaterThan(5);
    expect(Math.min(...gaps)).toBeGreaterThanOrEqual(2);
    expect(Math.max(...gaps)).toBeLessThanOrEqual(6.5);
  });

  it("closes fully at the middle of a blink and is open outside it", () => {
    const s = { nextAt: 10, double: false };
    const rand = seeded(1);
    expect(blinkAt(s, 9.9, rand).closed).toBe(0);
    expect(blinkAt(s, 10 + BLINK_S / 2, rand).closed).toBeCloseTo(1, 5);
    expect(blinkAt(s, 10 + BLINK_S * 0.95, rand).closed).toBeLessThan(0.15);
  });
});

describe("gaze", () => {
  it("looks straight ahead at a point in front", () => {
    const g = gazeAngles([0, 1, 0], [0, 1, 5]);
    expect(g.yaw).toBeCloseTo(0);
    expect(g.pitch).toBeCloseTo(0);
  });

  it("turns toward things and stays within natural limits", () => {
    expect(gazeAngles([0, 0, 0], [1, 0, 5]).yaw).toBeGreaterThan(0.1);
    expect(gazeAngles([0, 0, 0], [0, 1, 5]).pitch).toBeGreaterThan(0.1);
    const far = gazeAngles([0, 0, 0], [50, -50, 1]);
    expect(Math.abs(far.yaw)).toBeLessThanOrEqual(0.5);
    expect(Math.abs(far.pitch)).toBeLessThanOrEqual(0.35);
  });
});

describe("trunk reach", () => {
  const total = TRUNK.lengths.reduce((a, b) => a + b, 0);

  it("hangs straight down at rest", () => {
    const [z, y] = trunkTip(new Array(8).fill(0), TRUNK);
    expect(z).toBeCloseTo(0);
    expect(y).toBeCloseTo(-total);
  });

  it.each([
    ["forward", [0.45, -0.4]],
    ["to the chin", [0.2, -0.2]],
    ["up", [0.3, 0.2]],
    ["slightly forward and down", [0.1, -0.6]],
  ] as const)("reaches %s", (_, target) => {
    const a = reachTrunk([target[0], target[1]], TRUNK);
    const tip = trunkTip(a, TRUNK);
    expect(Math.hypot(tip[0] - target[0], tip[1] - target[1])).toBeLessThan(0.03);
  });

  it("never bends a joint past its limit", () => {
    for (const target of [[2, 2], [-2, 0], [0, 3], [0.1, -0.1]] as [number, number][]) {
      const a = reachTrunk(target, TRUNK);
      a.forEach((v, i) => {
        expect(v).toBeGreaterThanOrEqual(TRUNK.min[i] - 1e-9);
        expect(v).toBeLessThanOrEqual(TRUNK.max[i] + 1e-9);
      });
    }
  });

  it("gets closer to a target it can't reach", () => {
    const target: [number, number] = [2, 0];
    const a = reachTrunk(target, TRUNK);
    const tip = trunkTip(a, TRUNK);
    const start = trunkTip(new Array(8).fill(0), TRUNK);
    expect(Math.hypot(tip[0] - 2, tip[1])).toBeLessThan(Math.hypot(start[0] - 2, start[1]));
  });
});
