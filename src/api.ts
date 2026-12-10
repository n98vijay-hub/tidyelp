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

export type FileItem = { path: string; size: number };
export type StorageReport = {
  duplicates: { keep: string; extra: FileItem[] }[];
  old_installers: FileItem[];
  large_files: FileItem[];
  duplicate_bytes: number;
  installer_bytes: number;
};
export type Fix = "free_space" | "clear_old_temp";
export type Problem = { id: string; title: string; why: string; fix: Fix | null };
export type ScanResult =
  | { result: "clean"; engine: string; files: number }
  | { result: "threats"; engine: string; found: string[] }
  | { result: "no_engine"; hint: string }
  | { result: "failed"; engine: string; message: string };

export async function storageReport(): Promise<StorageReport> {
  if (inTauri) return invoke("storage_report");
  const gb = 1024 ** 3;
  return {
    duplicates: [{ keep: "/Pictures/beach.jpg", extra: [{ path: "/Downloads/beach (1).jpg", size: 0.004 * gb }] }],
    old_installers: [{ path: "/Downloads/Zoom_setup.exe", size: 0.09 * gb }],
    large_files: [{ path: "/Videos/old-backup.zip", size: 6.2 * gb }],
    duplicate_bytes: 0.004 * gb,
    installer_bytes: 0.09 * gb,
  };
}

export async function trashFiles(paths: string[]): Promise<number> {
  return inTauri ? invoke("trash_files", { paths }) : 0;
}

export async function findProblems(): Promise<Problem[]> {
  if (inTauri) return invoke("find_problems");
  return [{ id: "temp-large", title: "Lots of old temporary files", why: "Temporary files are taking 2.4 GB. Apps leave these behind.", fix: "clear_old_temp" }];
}

export async function applyFix(fix: Fix): Promise<number> {
  return inTauri ? invoke("apply_fix", { fix }) : 2.4 * 1024 ** 3;
}

export async function scanForViruses(): Promise<ScanResult> {
  return inTauri ? invoke("scan_for_viruses") : { result: "clean", engine: "Microsoft Defender", files: 12 };
}

export function gb(bytes: number): string {
  const g = bytes / 1024 ** 3;
  return g >= 1 ? `${g.toFixed(1)} GB` : `${Math.max(1, Math.round(bytes / 1024 ** 2))} MB`;
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export type DigestSettings = { enabled: boolean; time: string; last_sent: string | null; name: string | null };
export type Digest = { title: string; body: string };
let sampleDigest: DigestSettings = { enabled: true, time: "08:00", last_sent: null, name: null };

export async function getDigestSettings(): Promise<DigestSettings> {
  return inTauri ? invoke("get_digest_settings") : sampleDigest;
}

export async function setDigestSettings(enabled: boolean, time: string, name: string | null): Promise<DigestSettings> {
  if (inTauri) return invoke("set_digest_settings", { enabled, time, name });
  sampleDigest = { ...sampleDigest, enabled, time, name };
  return sampleDigest;
}

export async function sendDigestNow(): Promise<Digest> {
  if (inTauri) return invoke("send_digest_now");
  return { title: "Good morning! Health score 72", body: "3 new files in Downloads to sort. 48 GB free on Main disk. 1 thing to look at: lots of old temporary files." };
}

export type BrainIntent =
  | { kind: "job"; job: string; reply: string }
  | { kind: "learn"; fact: string; reply: string }
  | { kind: "name"; name: string; reply: string }
  | { kind: "chat"; reply: string };

/** Asks the local AI model. Null means it isn't available; use the built-in rules. */
export async function askPip(text: string, model: string, name: string | null, facts: string[]): Promise<BrainIntent | null> {
  return inTauri ? invoke("ask_pip", { text, model, name, facts }) : null;
}

export async function localAiAvailable(): Promise<boolean> {
  return inTauri ? invoke("local_ai_available") : false;
}
