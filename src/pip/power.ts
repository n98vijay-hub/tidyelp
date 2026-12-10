// Battery saver for Pip. "auto" slows Pip down when the computer runs on
// battery at or below 30%; "low" always; "hd" never.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";

export type Graphics = "auto" | "hd" | "low";
export type PowerStatus = { on_battery: boolean | null; percent: number | null };

export const LOW_BATTERY = 30;

/** Whether Pip should save power now. Unknown battery state never triggers it. */
export function savingPower(g: Graphics, p: PowerStatus | null): boolean {
  if (g === "low") return true;
  if (g === "hd") return false;
  return p?.on_battery === true && p.percent !== null && p.percent <= LOW_BATTERY;
}

export async function powerStatus(): Promise<PowerStatus | null> {
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return null;
  return invoke<PowerStatus>("power_status").catch(() => null);
}

/** Checks the battery every minute and says whether Pip should save power. */
export function useSavingPower(g: Graphics): boolean {
  const [power, setPower] = useState<PowerStatus | null>(null);
  useEffect(() => {
    if (g !== "auto") return;
    let live = true;
    const check = () => powerStatus().then((p) => live && setPower(p));
    check();
    const t = window.setInterval(check, 60_000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, [g]);
  return savingPower(g, power);
}
