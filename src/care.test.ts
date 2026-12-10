import { describe, expect, it } from "vitest";
import type { CareReport } from "./api";
import { crashText, forecastWait, growingText, startupSummary } from "./care";

const base: CareReport = {
  forecast: null,
  disk_days: 0,
  growing: [],
  startup: [],
  crashes: [],
  crashes_supported: true,
  startup_settings: true,
};

describe("care wording", () => {
  it("says how many more days a forecast needs", () => {
    expect(forecastWait({ ...base, disk_days: 6 })).toBe("Pip needs 1 more day of free-space readings before it can look ahead.");
    expect(forecastWait({ ...base, disk_days: 2 })).toContain("5 more days");
    expect(forecastWait({ ...base, disk_days: 9 })).toContain("isn't shrinking");
    const f = { mount: "/", free_gb: 1, gb_per_day: 1, days_left: 1, readings: 7, text: "x" };
    expect(forecastWait({ ...base, forecast: f })).toBeNull();
  });

  it("describes growing memory in plain units", () => {
    expect(growingText({ name: "Browser", from_mb: 900, to_mb: 2400, minutes: 110 })).toBe(
      "Browser went from 900 MB to 2.3 GB of memory over 2 hours. Restarting it usually gives the memory back.",
    );
    expect(growingText({ name: "A", from_mb: 100, to_mb: 500, minutes: 60 })).toContain("over 60 minutes");
  });

  it("summarises login items and crashes", () => {
    expect(startupSummary([])).toBe("Pip found nothing set to start at login.");
    expect(startupSummary([{ name: "A", source: "s", enabled: true }])).toBe("1 item starts when you log in.");
    expect(
      startupSummary([
        { name: "A", source: "s", enabled: true },
        { name: "B", source: "s", enabled: false },
      ]),
    ).toBe("1 of 2 items start when you log in. The rest are turned off.");
    expect(crashText({ app: "Mail", count: 1 })).toBe("Mail closed unexpectedly once this week.");
    expect(crashText({ app: "Mail", count: 3 })).toBe("Mail closed unexpectedly 3 times this week.");
  });
});
