import { describe, expect, it } from "vitest";
import type { Activity } from "./api";
import { filterActivity, kindLabel, pipDidToday } from "./activity";

const base: Activity = { id: 1, at: 0, kind: "did", actor: "pip", job: "file-by-rule", summary: "", count: 1, bytes: 0, batch: 1, undoable: true };
const list: Activity[] = [
  { ...base, id: 1 },
  { ...base, id: 2, kind: "held", undoable: false, batch: null },
  { ...base, id: 3, kind: "noticed", job: "watch", undoable: false, batch: null },
  { ...base, id: 4, actor: "you", job: "file" },
];

describe("activity log", () => {
  it("filters by who acted", () => {
    expect(filterActivity(list, "all").map((a) => a.id)).toEqual([1, 2, 3, 4]);
    expect(filterActivity(list, "pip").map((a) => a.id)).toEqual([1]);
    expect(filterActivity(list, "you").map((a) => a.id)).toEqual([4]);
    expect(filterActivity(list, "held").map((a) => a.id)).toEqual([2]);
  });

  it("labels kinds in plain words", () => {
    expect(kindLabel(list[1])).toBe("Held back");
  });

  it("knows whether there is anything of Pip's to undo today", () => {
    const now = new Date(2026, 11, 14, 15, 0);
    const today = new Date(2026, 11, 14, 9, 0).getTime() / 1000;
    const yesterday = new Date(2026, 11, 13, 22, 0).getTime() / 1000;
    expect(pipDidToday([{ ...base, at: today }], now)).toBe(true);
    expect(pipDidToday([{ ...base, at: yesterday }], now)).toBe(false);
    expect(pipDidToday([{ ...base, at: today, undoable: false }], now)).toBe(false);
    expect(pipDidToday([{ ...base, at: today, actor: "you" }], now)).toBe(false);
  });
});

import { minutesUntilTomorrow } from "./activity";

describe("pause until tomorrow", () => {
  it("counts to 6 am the next day", () => {
    expect(minutesUntilTomorrow(new Date(2026, 11, 14, 22, 0))).toBe(8 * 60);
    expect(minutesUntilTomorrow(new Date(2026, 11, 14, 2, 0))).toBe(28 * 60);
  });
});
