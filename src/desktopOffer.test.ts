import { describe, expect, it } from "vitest";
import { shouldOfferDesktopPip } from "./settings";

const store = (v: string | null) => ({ getItem: () => v });
const off = { enabled: false, on_top: false, quiet: false, hidden_until: 0 };

describe("desktop Pip offer", () => {
  it("is offered once, only while the desktop Pip is off", () => {
    expect(shouldOfferDesktopPip(off, store(null))).toBe(true);
    expect(shouldOfferDesktopPip(off, store("no"))).toBe(false);
    expect(shouldOfferDesktopPip({ ...off, enabled: true }, store(null))).toBe(false);
  });

  it("isn't offered outside the desktop app", () => {
    expect(shouldOfferDesktopPip(null, store(null))).toBe(false);
  });
});
