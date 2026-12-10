// Small helpers for the Phase 2 panels. Kept apart from React so they can be tested.
import type { DiskDay, Proposal, RuleKind } from "./api";

export type DiskSeries = { mount: string; points: { day: string; free_gb: number; total_gb: number }[] };

/** Groups daily rows by disk, oldest day first. */
export function seriesByDisk(rows: DiskDay[]): DiskSeries[] {
  const by = new Map<string, DiskSeries>();
  for (const r of [...rows].sort((a, b) => a.day.localeCompare(b.day))) {
    const s = by.get(r.mount) ?? { mount: r.mount, points: [] };
    s.points.push({ day: r.day, free_gb: r.free_gb, total_gb: r.total_gb });
    by.set(r.mount, s);
  }
  return [...by.values()];
}

/** One sentence on how free space changed, from the real recorded days only. */
export function trendText(s: DiskSeries): string {
  const first = s.points[0];
  const last = s.points[s.points.length - 1];
  if (!first || s.points.length < 2) return "Pip records free space once a day. Check back tomorrow to see a trend.";
  const diff = Math.round((last.free_gb - first.free_gb) * 10) / 10;
  const since = new Date(first.day + "T00:00:00").toLocaleDateString(undefined, { month: "short", day: "numeric" });
  if (Math.abs(diff) < 0.5) return `About the same free space as on ${since}.`;
  return diff < 0 ? `${Math.abs(diff)} GB less free space than on ${since}.` : `${diff} GB more free space than on ${since}.`;
}

/** SVG polyline points for free space, scaled to a width × height box. */
export function sparkline(s: DiskSeries, width: number, height: number): string {
  const n = s.points.length;
  if (n === 0) return "";
  const max = Math.max(...s.points.map((p) => p.total_gb), 1);
  return s.points
    .map((p, i) => {
      const x = n === 1 ? width / 2 : (i / (n - 1)) * width;
      const y = height - (p.free_gb / max) * height;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

export function ruleLabel(kind: RuleKind, value: string): string {
  return kind === "extension" ? `.${value} files` : `Names with "${value}"`;
}

export function proposalText(p: Proposal): string {
  return `You've put ${ruleLabel(p.kind, p.value).toLowerCase()} in Documents/${p.folder} ${p.times} times. Always file them there?`;
}
