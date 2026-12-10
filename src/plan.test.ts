import { describe, expect, it } from "vitest";
import { allSteps, byFolder, runLabel, toggleStep } from "./plan";

const plan = {
  source: "local_ai" as const,
  summary: "x",
  dropped: [],
  steps: [
    { item_id: 1, file_name: "a.jpg", folder: "Trips", why: "" },
    { item_id: 2, file_name: "b.pdf", folder: "Bills", why: "" },
    { item_id: 3, file_name: "c.jpg", folder: "Trips", why: "" },
  ],
};

describe("plan preview", () => {
  it("starts with every step ticked and toggles", () => {
    const all = allSteps(plan);
    expect([...all]).toEqual([1, 2, 3]);
    const less = toggleStep(all, 2);
    expect(less.has(2)).toBe(false);
    expect(all.has(2)).toBe(true);
    expect(toggleStep(less, 2).has(2)).toBe(true);
  });

  it("groups by folder", () => {
    expect(byFolder(plan.steps).map(([f, s]) => [f, s.length])).toEqual([
      ["Bills", 1],
      ["Trips", 2],
    ]);
  });

  it("labels the run button", () => {
    expect(runLabel(0)).toBe("Tick at least one step");
    expect(runLabel(1)).toBe("Do 1 step");
    expect(runLabel(3)).toBe("Do 3 steps");
  });
});
