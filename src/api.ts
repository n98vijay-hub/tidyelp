// Bridge to the Rust core. Falls back to sample data when run in a plain
// browser (`npm run dev`) so the UI can be worked on without the desktop shell.
import { invoke } from "@tauri-apps/api/core";

export type Suggestion = {
  path: string;
  file_name: string;
  category: string;
  destination: string;
  reason: string;
  sensitive: boolean;
};
export type MoveRecord = { from: string; to: string };
export type Status = {
  disks: { name: string; mount: string; total_gb: number; free_gb: number }[];
  memory_used_pct: number;
  cpu_used_pct: number;
  top_apps: { name: string; memory_mb: number }[];
  health_score: number;
};

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const sample: Suggestion[] = [
  { path: "/Downloads/scan_0012.txt", file_name: "scan_0012.txt", category: "Government ID", destination: "Personal/Government IDs", reason: "Found a Social Security number pattern", sensitive: true },
  { path: "/Downloads/W2_2026.pdf", file_name: "W2_2026.pdf", category: "Tax", destination: "Finance/Taxes", reason: "Name looks like a tax form", sensitive: false },
  { path: "/Downloads/Zoom_setup.exe", file_name: "Zoom_setup.exe", category: "Installer", destination: "Installers", reason: "Installer file, usually safe to remove after installing", sensitive: false },
];

export async function scanDownloads(): Promise<Suggestion[]> {
  return inTauri ? invoke("scan_downloads") : sample;
}

export async function applySuggestion(path: string): Promise<MoveRecord> {
  return inTauri ? invoke("apply_suggestion", { path }) : { from: path, to: "/Documents/" + path };
}

export async function undoLast(): Promise<string | null> {
  return inTauri ? invoke("undo_last") : null;
}

export async function systemStatus(): Promise<Status> {
  if (inTauri) return invoke("system_status");
  return {
    disks: [{ name: "Main disk", mount: "/", total_gb: 512, free_gb: 48 }],
    memory_used_pct: 61,
    cpu_used_pct: 12,
    top_apps: [{ name: "Chrome", memory_mb: 2150 }],
    health_score: 72,
  };
}
