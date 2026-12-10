import { describe, expect, it } from "vitest";
import { savingPower } from "./power";

describe("battery saver", () => {
  it("in auto, saves only on battery at or below 30%", () => {
    expect(savingPower("auto", { on_battery: true, percent: 30 })).toBe(true);
    expect(savingPower("auto", { on_battery: true, percent: 31 })).toBe(false);
    expect(savingPower("auto", { on_battery: false, percent: 5 })).toBe(false);
  });

  it("never guesses when the battery state is unknown", () => {
    expect(savingPower("auto", { on_battery: true, percent: null })).toBe(false);
    expect(savingPower("auto", { on_battery: null, percent: 10 })).toBe(false);
    expect(savingPower("auto", null)).toBe(false);
  });

  it("follows the user's explicit choice", () => {
    expect(savingPower("low", null)).toBe(true);
    expect(savingPower("hd", { on_battery: true, percent: 1 })).toBe(false);
  });
});
