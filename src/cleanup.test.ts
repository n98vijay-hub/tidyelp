import { describe, expect, it } from "vitest";
import type { SpaceView } from "./api";
import { initialChoice, keepCopy, selectedBytes, selectSuggested, toggle, withoutTrashed } from "./cleanup";

const view: SpaceView = {
  duplicates: [{ group: 1, size: 10, copies: [{ id: 1, path: "/Documents/a.jpg", size: 10 }, { id: 2, path: "/Downloads/a.jpg", size: 10 }] }],
  old_installers: [{ id: 3, path: "/Downloads/setup.exe", size: 100 }],
  large_files: [{ id: 4, path: "/Videos/big.mov", size: 5000 }],
  duplicate_bytes: 10,
  installer_bytes: 100,
  skipped_online_only: 0,
};

describe("cleanup choices", () => {
  it("starts with nothing ticked and the first copy kept", () => {
    const c = initialChoice(view);
    expect(c.trash.size).toBe(0);
    expect(c.keep[1]).toBe(1);
  });

  it("never lets the kept copy be ticked", () => {
    const c = toggle(initialChoice(view), 1);
    expect(c.trash.has(1)).toBe(false);
  });

  it("switching the kept copy unticks it", () => {
    let c = toggle(initialChoice(view), 2);
    expect(c.trash.has(2)).toBe(true);
    c = keepCopy(c, 1, 2);
    expect(c.trash.has(2)).toBe(false);
    expect(toggle(c, 2).trash.has(2)).toBe(false);
  });

  it("suggests extra copies and old installers, not large files", () => {
    const c = selectSuggested(initialChoice(view), view);
    expect([...c.trash].sort()).toEqual([2, 3]);
    expect(selectedBytes(c, view)).toBe(110);
  });

  it("drops trashed files and groups with one copy left", () => {
    const v = withoutTrashed(view, new Set([2, 3]));
    expect(v.duplicates).toHaveLength(0);
    expect(v.old_installers).toHaveLength(0);
    expect(v.large_files).toHaveLength(1);
  });
});

import { gb } from "./api";
describe("sizes", () => {
  it("never shows a size for nothing", () => {
    expect(gb(0)).toBe("0 MB");
    expect(gb(22)).toBe("less than 1 MB");
    expect(gb(5 * 1024 ** 2)).toBe("5 MB");
    expect(gb(2.5 * 1024 ** 3)).toBe("2.5 GB");
  });
});
