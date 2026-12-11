// Wording for the "Looking ahead" panel. Kept apart from React so it can be tested.
import { friendlyAppName } from "./appName";
import type { CareReport, CrashCount, Growing, StartupItem } from "./api";
/** Matches care::MIN_DAYS in the Rust core. */
export const MIN_FORECAST_DAYS = 7;

/** Why there is no forecast yet, or null when there is one. */
export function forecastWait(r: CareReport): string | null {
  if (r.forecast) return null;
  if (r.disk_days < MIN_FORECAST_DAYS) {
    const left = MIN_FORECAST_DAYS - r.disk_days;
    return `Pip needs ${left} more day${left === 1 ? "" : "s"} of free-space readings before it can look ahead.`;
  }
  return "Free space isn't shrinking steadily, so there's nothing to warn about.";
}

function mb(n: number): string {
  return n >= 1024 ? `${(n / 1024).toFixed(1)} GB` : `${n} MB`;
}

function duration(minutes: number): string {
  if (minutes < 90) return `${minutes} minutes`;
  return `${Math.round(minutes / 60)} hours`;
}

export function growingText(g: Growing): string {
  return `${friendlyAppName(g.name)} went from ${mb(g.from_mb)} to ${mb(g.to_mb)} of memory over ${duration(g.minutes)}. Restarting it usually gives the memory back.`;
}

export function startupSummary(items: StartupItem[]): string {
  const on = items.filter((i) => i.enabled).length;
  if (items.length === 0) return "Pip found nothing set to start at login.";
  if (on === items.length) return `${on} item${on === 1 ? "" : "s"} start${on === 1 ? "s" : ""} when you log in.`;
  return `${on} of ${items.length} items start when you log in. The rest are turned off.`;
}

export function crashText(c: CrashCount): string {
  return `${c.app} closed unexpectedly ${c.count === 1 ? "once" : `${c.count} times`} this week.`;
}
