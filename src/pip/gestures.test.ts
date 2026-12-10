import { describe, expect, it } from "vitest";
import { gestureAt } from "./gestures";

describe("gestures", () => {
  it("carry reaches toward the cards, then places at the portals", () => {
    const grab = gestureAt("carry", 0.3)!;
    const place = gestureAt("carry", 0.82)!;
    expect(grab.turnY).toBeLessThan(-0.4);
    expect(grab.look).toBe("cards");
    expect(place.turnY).toBeGreaterThan(0.4);
    expect(place.look).toBe("portals");
  });

  it("holds the card only between grip and place", () => {
    expect(gestureAt("carry", 0.1)!.holding).toBe(false);
    expect(gestureAt("carry", 0.5)!.holding).toBe(true);
    expect(gestureAt("carry", 0.95)!.holding).toBe(false);
  });

  it("lifts the card while carrying it across", () => {
    expect(gestureAt("carry", 0.55)!.reachY).toBeGreaterThan(gestureAt("carry", 0.25)!.reachY + 0.3);
  });

  it("moves smoothly: no jumps between nearby phases", () => {
    for (let p = 0; p < 1; p += 0.01) {
      const a = gestureAt("carry", p)!;
      const b = gestureAt("carry", p + 0.01)!;
      expect(Math.abs(a.turnY - b.turnY)).toBeLessThan(0.1);
      expect(Math.abs(a.reachY - b.reachY)).toBeLessThan(0.1);
    }
  });

  it("has no gesture for a reduced-motion fade, and clamps the phase", () => {
    expect(gestureAt("fade", 0.5)).toBeNull();
    expect(gestureAt("carry", -1)).toEqual(gestureAt("carry", 0));
    expect(gestureAt("carry", 2)).toEqual(gestureAt("carry", 1));
  });
});
