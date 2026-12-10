import { describe, expect, it } from "vitest";
import { proposalText, ruleLabel, seriesByDisk, sparkline, trendText } from "./insights";

const rows = [
  { day: "2026-12-02", mount: "/", total_gb: 100, free_gb: 30 },
  { day: "2026-12-01", mount: "/", total_gb: 100, free_gb: 40 },
  { day: "2026-12-01", mount: "D:", total_gb: 50, free_gb: 10 },
];

describe("storage history", () => {
  it("groups by disk, oldest first", () => {
    const s = seriesByDisk(rows);
    expect(s.map((x) => x.mount)).toEqual(["/", "D:"]);
    expect(s[0].points.map((p) => p.free_gb)).toEqual([40, 30]);
  });

  it("describes the change honestly", () => {
    const [root, d] = seriesByDisk(rows);
    expect(trendText(root)).toMatch(/^10 GB less free space than on /);
    expect(trendText(d)).toMatch(/Check back tomorrow/);
  });

  it("draws free space against disk size", () => {
    expect(sparkline(seriesByDisk(rows)[0], 100, 50)).toBe("0.0,30.0 100.0,35.0");
  });
});

describe("rules", () => {
  it("labels rules and offers", () => {
    expect(ruleLabel("extension", "stl")).toBe(".stl files");
    expect(ruleLabel("name_contains", "invoice")).toBe('Names with "invoice"');
    expect(proposalText({ kind: "extension", value: "stl", folder: "Hobbies/3D", times: 2 })).toBe(
      "You've put .stl files in Documents/Hobbies/3D 2 times. Always file them there?",
    );
  });
});
