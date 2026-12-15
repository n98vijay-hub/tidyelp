// Bridge to the Rust core. Falls back to sample data when run in a plain
// browser (`npm run dev`) so the UI can be worked on without the desktop shell.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type OrganizeItem = {
  id: number;
  file_name: string;
  category: string;
  destination: string;
  reason: string;
  sensitive: boolean;
  syncs_to: string | null;
  /** Download Guardian warning signs. Not virus detections. */
  signals: Signal[];
};
export type Signal = { kind: string; text: string };
export type RuleKind = "extension" | "name_contains";
export type Rule = { id: number; kind: RuleKind; value: string; folder: string; created_at: number; /** Pip files matches on its own (Autopilot). */ auto: boolean };
export type Proposal = { kind: RuleKind; value: string; folder: string; times: number };
export type Done = { entry_id: number; to: string | null; bytes: number; proposal: Proposal | null };
export type Undone = { restored_to: string | null; how_to: string | null };
export type Entry = {
  id: number;
  batch: number;
  created_at: number;
  op: "move" | "trash";
  src: string;
  dst: string | null;
  size: number;
  status: "pending" | "done" | "failed" | "undone";
  detail: string | null;
  undone_at: number | null;
};
export type Status = {
  disks: { name: string; mount: string; total_gb: number; free_gb: number }[];
  memory_used_pct: number;
  cpu_used_pct: number;
  top_apps: { name: string; memory_mb: number }[];
  health_score: number;
};

const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

// Sample data for `npm run dev` in a plain browser only. The desktop app never uses it.
const sample: OrganizeItem[] = [
  { id: 1, file_name: "scan_0012.txt", category: "Government ID", destination: "Documents/Personal/Government IDs", reason: "Found a Social Security number pattern", sensitive: true, syncs_to: null, signals: [] },
  { id: 2, file_name: "W2_2026.pdf", category: "Tax", destination: "Documents/Finance/Taxes", reason: "Name looks like a tax form", sensitive: false, syncs_to: "OneDrive", signals: [] },
  { id: 3, file_name: "invoice.pdf.exe", category: "Installer", destination: "Documents/Installers", reason: "Installer file, usually safe to remove after installing", sensitive: false, syncs_to: null, signals: [{ kind: "double_extension", text: "It's named like a .pdf file but it's a program (.exe)" }] },
];
let sampleHistory: Entry[] = [];

export async function scanDownloads(): Promise<OrganizeItem[]> {
  return inTauri ? invoke("scan_downloads") : sample;
}

/** Files an item. `folder` is a folder inside Documents the user picked instead of Pip's. */
/** Moves one download (an installer the user is done with) to the Trash. */
export async function trashDownload(id: number): Promise<Done> {
  if (inTauri) return invoke("trash_download", { id });
  return { entry_id: 1, to: null, bytes: 1000, proposal: null };
}

export async function fileItem(id: number, folder?: string): Promise<Done> {
  if (inTauri) return invoke("file_item", { id, folder: folder ?? null });
  const s = sample.find((x) => x.id === id)!;
  sampleHistory = [{ id: sampleHistory.length + 1, batch: 1, created_at: Date.now() / 1000, op: "move", src: "/Downloads/" + s.file_name, dst: "/" + s.destination + "/" + s.file_name, size: 1000, status: "done", detail: null, undone_at: null }, ...sampleHistory];
  return { entry_id: sampleHistory[0].id, to: sampleHistory[0].dst, bytes: 1000, proposal: null };
}

export async function scanDownload(id: number): Promise<ScanResult> {
  return inTauri ? invoke("scan_download", { id }) : { result: "no_engine", hint: "Sample mode has no antivirus." };
}

let sampleRules: Rule[] = [];

export async function listRules(): Promise<Rule[]> {
  return inTauri ? invoke("list_rules") : sampleRules;
}

export async function saveRule(kind: RuleKind, value: string, folder: string): Promise<Rule[]> {
  if (inTauri) return invoke("save_rule", { kind, value, folder });
  return (sampleRules = [...sampleRules, { id: Date.now(), kind, value, folder, created_at: Date.now() / 1000, auto: false }]);
}

export async function deleteRule(id: number): Promise<Rule[]> {
  if (inTauri) return invoke("delete_rule", { id });
  return (sampleRules = sampleRules.filter((r) => r.id !== id));
}

/** Lets a rule file matching downloads on its own, or stops it. */
export async function setRuleAuto(id: number, auto: boolean): Promise<Rule[]> {
  if (inTauri) return invoke("set_rule_auto", { id, auto });
  return (sampleRules = sampleRules.map((r) => (r.id === id ? { ...r, auto } : r)));
}

export type AutopilotStatus = {
  paused: boolean;
  left_today: number;
  daily_limit: number;
  /** [file name, seconds until Pip files it] */
  waiting: [string, number][];
  watching: boolean;
};

export async function autopilotStatus(): Promise<AutopilotStatus> {
  return inTauri ? invoke("autopilot_status") : { paused: false, left_today: 50, daily_limit: 50, waiting: [], watching: true };
}

export async function setAutopilotPaused(paused: boolean): Promise<void> {
  if (inTauri) await invoke("set_autopilot_paused", { paused });
}

/** A download Autopilot filed. Undo with undoPlan(batch). */
export type AutopilotFiled = { file_name: string; destination: string; rule_id: number; item: number; batch: number };

export async function onAutopilot(filed: (f: AutopilotFiled) => void, waiting: () => void): Promise<() => void> {
  if (!inTauri) return () => {};
  const a = await listen<AutopilotFiled>("autopilot-filed", (e) => filed(e.payload));
  const b = await listen<number>("autopilot-waiting", () => waiting());
  return () => {
    a();
    b();
  };
}

export async function declineRule(p: Proposal): Promise<void> {
  if (inTauri) await invoke("decline_rule", { kind: p.kind, value: p.value, folder: p.folder });
}

export type DiskDay = { day: string; mount: string; total_gb: number; free_gb: number };

export type Forecast = { mount: string; free_gb: number; gb_per_day: number; days_left: number; readings: number; text: string };
export type Growing = { name: string; from_mb: number; to_mb: number; minutes: number };
export type StartupItem = { name: string; source: string; enabled: boolean };
export type CrashCount = { app: string; count: number };
export type CareReport = {
  forecast: Forecast | null;
  disk_days: number;
  growing: Growing[];
  startup: StartupItem[];
  crashes: CrashCount[];
  crashes_supported: boolean;
  startup_settings: boolean;
};

/** Read-only look ahead. Nothing here changes the computer. */
export async function careReport(): Promise<CareReport> {
  if (inTauri) return invoke("care_report");
  return {
    forecast: {
      mount: "/",
      free_gb: 38,
      gb_per_day: 1.2,
      days_left: 31,
      readings: 14,
      text: "At the rate of the last 14 days (about 1.2 GB a day), your main disk could be full in about 4 weeks. This is an estimate from past readings, not a promise.",
    },
    disk_days: 14,
    growing: [{ name: "Example Browser", from_mb: 900, to_mb: 2400, minutes: 110 }],
    startup: [
      { name: "Cloud Sync", source: "Starts when you sign in", enabled: true },
      { name: "Chat", source: "Starts when you sign in", enabled: false },
    ],
    crashes: [{ app: "Photo Editor", count: 3 }],
    crashes_supported: true,
    startup_settings: true,
  };
}

export async function openStartupSettings(): Promise<void> {
  if (inTauri) return invoke("open_startup_settings");
}

export async function diskHistory(): Promise<DiskDay[]> {
  if (inTauri) return invoke("disk_history");
  return [40, 38, 35, 41, 30].map((free, i) => ({ day: `2026-12-0${i + 1}`, mount: "/", total_gb: 512, free_gb: free }));
}

export async function getAutostart(): Promise<boolean> {
  return inTauri ? invoke("get_autostart") : false;
}

export async function setAutostart(enabled: boolean): Promise<boolean> {
  return inTauri ? invoke("set_autostart", { enabled }) : enabled;
}

/** Calls back when the app notices new downloads. Returns a function that stops listening. */
export async function onDownloadsChanged(cb: (count: number) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  return listen<number>("downloads-changed", (e) => cb(e.payload));
}

export async function undoLast(): Promise<Undone | null> {
  return inTauri ? invoke("undo_last") : null;
}

export async function undoEntry(id: number): Promise<Undone> {
  if (inTauri) return invoke("undo_entry", { id });
  sampleHistory = sampleHistory.map((e) => (e.id === id ? { ...e, status: "undone" } : e));
  return { restored_to: "/Downloads", how_to: null };
}

/** One line of Pip's diary (the activity log). */
export type Activity = {
  id: number;
  at: number;
  kind: "did" | "held" | "would_have" | "asked" | "declined" | "undone" | "noticed";
  actor: "pip" | "you";
  job: string;
  summary: string;
  count: number;
  bytes: number;
  batch: number | null;
  undoable: boolean;
};

const sampleActivity: Activity[] = [
  { id: 3, at: Date.now() / 1000 - 60, kind: "did", actor: "pip", job: "file-by-rule", summary: "Filed invoice-0042.pdf into Documents/Invoices by your automatic rule", count: 1, bytes: 120000, batch: 9, undoable: true },
  { id: 2, at: Date.now() / 1000 - 120, kind: "held", actor: "pip", job: "file-by-rule", summary: "Left a private document for you: Pip never moves private documents on its own", count: 0, bytes: 0, batch: null, undoable: false },
  { id: 1, at: Date.now() / 1000 - 180, kind: "noticed", actor: "pip", job: "watch", summary: "Noticed 2 new downloads", count: 2, bytes: 0, batch: null, undoable: false },
];

export async function activityLog(): Promise<Activity[]> {
  return inTauri ? invoke("activity_log") : sampleActivity;
}

/** Puts back everything Pip did on its own since local midnight. */
export async function undoPipToday(): Promise<BatchUndone> {
  return inTauri ? invoke("undo_pip_today", { utcOffsetMinutes: -new Date().getTimezoneOffset() }) : { undone: 1, failed: [] };
}

export type Level = "hands_on" | "helper" | "autopilot";
export type PauseState = { state: "running" } | { state: "until"; at: number } | { state: "until_resumed" };
export type Tier = "watch" | "do_and_tell" | "prepare_and_ask" | "never_alone";
export type Autonomy = {
  level: Level;
  pause: PauseState;
  left_today: number;
  daily_limit: number;
  jobs: { job: string; describe: string; ceiling: Tier }[];
};

let sampleAutonomy: Autonomy = {
  level: "helper",
  pause: { state: "running" },
  left_today: 48,
  daily_limit: 50,
  jobs: [
    { job: "file-by-rule", describe: "File new downloads into Documents by your rules", ceiling: "do_and_tell" },
    { job: "trash-duplicates", describe: "Move extra copies of the same file to the Trash", ceiling: "prepare_and_ask" },
    { job: "empty-trash", describe: "Empty the Trash", ceiling: "never_alone" },
  ],
};

export async function getAutonomy(): Promise<Autonomy> {
  return inTauri ? invoke("get_autonomy") : sampleAutonomy;
}

export async function setAutonomyLevel(level: Level): Promise<void> {
  if (inTauri) return invoke("set_autonomy_level", { level });
  sampleAutonomy = { ...sampleAutonomy, level };
}

/** minutes 0 = until turned back on. */
export async function pausePip(minutes: number, resume = false): Promise<PauseState> {
  if (inTauri) return invoke("pause_pip", { minutes, resume });
  const pause: PauseState = resume ? { state: "running" } : minutes > 0 ? { state: "until", at: Date.now() / 1000 + minutes * 60 } : { state: "until_resumed" };
  sampleAutonomy = { ...sampleAutonomy, pause };
  return pause;
}

export type OfferKind = "try_out" | "turn_on";
export type Offer = { rule_id: number; kind: OfferKind; words: string };

let sampleOffers: Offer[] = [
  { rule_id: 1, kind: "try_out", words: "You filed .pdf files into Documents/Invoices 3 times in a row. Want Pip to try doing it for a week? It will only show you what it would have done." },
];

export async function autonomyOffers(): Promise<Offer[]> {
  return inTauri ? invoke("autonomy_offers") : sampleOffers;
}

export async function answerOffer(o: Offer, yes: boolean): Promise<Offer[]> {
  if (inTauri) return invoke("answer_offer", { ruleId: o.rule_id, kind: o.kind, yes });
  sampleOffers = sampleOffers.filter((x) => x !== o);
  return sampleOffers;
}

export type TidyBundle = {
  made_at: number;
  installer_ids: number[];
  copy_ids: number[];
  installer_bytes: number;
  copy_bytes: number;
  temp_files: number;
  temp_bytes: number;
};
export type TidyView = { bundle: TidyBundle | null; words: string | null; installer_offer: string | null; installers_auto: boolean; space_note: string | null };
export type TidyDone = { moved: number; moved_bytes: number; skipped: number };

let sampleTidy: TidyView = {
  bundle: { made_at: Date.now() / 1000, installer_ids: [1, 2], copy_ids: [3], installer_bytes: 900e6, copy_bytes: 20e6, temp_files: 40, temp_bytes: 300e6 },
  words: "2 old installers (858 MB), 1 extra copy (19 MB) and old temporary files (286 MB) (1.1 GB in all)",
  installer_offer: null,
  installers_auto: false,
  space_note: "Free space is 9.5 GB, under the 15 GB Pip aims to keep. Today's tidy frees 1.1 GB.",
};

export async function tidyToday(): Promise<TidyView> {
  return inTauri ? invoke("tidy_today") : sampleTidy;
}

export async function checkTidyNow(): Promise<TidyView> {
  return inTauri ? invoke("check_tidy_now") : sampleTidy;
}

export async function approveTidy(): Promise<TidyDone> {
  if (inTauri) return invoke("approve_tidy");
  sampleTidy = { ...sampleTidy, bundle: null, words: null };
  return { moved: 43, moved_bytes: 1.2e9, skipped: 0 };
}

export async function setInstallersAuto(yes: boolean): Promise<TidyView> {
  if (inTauri) return invoke("set_installers_auto", { yes });
  sampleTidy = { ...sampleTidy, installer_offer: null, installers_auto: yes };
  return sampleTidy;
}

export async function history(): Promise<Entry[]> {
  return inTauri ? invoke("history") : sampleHistory;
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

export type SpaceFile = { id: number; path: string; size: number };
export type SpaceGroup = { group: number; size: number; copies: SpaceFile[] };
export type SpaceView = {
  duplicates: SpaceGroup[];
  old_installers: SpaceFile[];
  large_files: SpaceFile[];
  duplicate_bytes: number;
  installer_bytes: number;
  skipped_online_only: number;
};
export type TrashOutcome = { batch: number; moved_bytes: number; moved: number; skipped: [string, string][] };
export type Fix = "free_space" | "clear_old_temp";
export type Problem = { id: string; title: string; why: string; fix: Fix | null };
export type ScanResult =
  | { result: "clean"; engine: string; files: number }
  | { result: "threats"; engine: string; found: string[] }
  | { result: "no_engine"; hint: string }
  | { result: "failed"; engine: string; message: string };

export async function storageReport(): Promise<SpaceView> {
  if (inTauri) return invoke("storage_report");
  const gb = 1024 ** 3;
  return {
    duplicates: [{ group: 1, size: 0.004 * gb, copies: [{ id: 10, path: "/Pictures/beach.jpg", size: 0.004 * gb }, { id: 11, path: "/Downloads/beach (1).jpg", size: 0.004 * gb }] }],
    old_installers: [{ id: 12, path: "/Downloads/Zoom_setup.exe", size: 0.09 * gb }],
    large_files: [{ id: 13, path: "/Videos/old-backup.zip", size: 6.2 * gb }],
    duplicate_bytes: 0.004 * gb,
    installer_bytes: 0.09 * gb,
    skipped_online_only: 0,
  };
}

export async function trashItems(ids: number[]): Promise<TrashOutcome> {
  return inTauri ? invoke("trash_items", { ids }) : { batch: 1, moved_bytes: 0, moved: ids.length, skipped: [] };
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
  if (bytes <= 0) return "0 MB";
  const g = bytes / 1024 ** 3;
  if (g >= 1) return `${g.toFixed(1)} GB`;
  const mb = bytes / 1024 ** 2;
  return mb >= 1 ? `${Math.round(mb)} MB` : "less than 1 MB";
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export type DigestSettings = {
  enabled: boolean;
  time: string;
  last_sent: string | null;
  watch_downloads: boolean;
  quiet_enabled: boolean;
  quiet_start: string;
  quiet_end: string;
};
export type Digest = { title: string; body: string };
let sampleDigest: DigestSettings = { enabled: true, time: "08:00", last_sent: null, watch_downloads: true, quiet_enabled: true, quiet_start: "22:00", quiet_end: "08:00" };

export async function getDigestSettings(): Promise<DigestSettings> {
  return inTauri ? invoke("get_digest_settings") : sampleDigest;
}

export async function setDigestSettings(enabled: boolean, time: string): Promise<DigestSettings> {
  if (inTauri) return invoke("set_digest_settings", { enabled, time });
  sampleDigest = { ...sampleDigest, enabled, time };
  return sampleDigest;
}

export async function setBackgroundSettings(s: Pick<DigestSettings, "watch_downloads" | "quiet_enabled" | "quiet_start" | "quiet_end">): Promise<DigestSettings> {
  if (inTauri)
    return invoke("set_background_settings", { watchDownloads: s.watch_downloads, quietEnabled: s.quiet_enabled, quietStart: s.quiet_start, quietEnd: s.quiet_end });
  return (sampleDigest = { ...sampleDigest, ...s });
}

export async function sendDigestNow(): Promise<Digest> {
  if (inTauri) return invoke("send_digest_now");
  return { title: "Good morning! Health score 72", body: "3 new files in Downloads to sort. 48 GB free on Main disk. 1 thing to look at: lots of old temporary files." };
}

export type Fact = { id: number; text: string; created_at: number };
export type Memory = { name: string | null; facts: Fact[]; stored_in: string | null };
let sampleMemory: Memory = { name: null, facts: [], stored_in: null };

export async function getMemory(): Promise<Memory> {
  return inTauri ? invoke("get_memory") : sampleMemory;
}

export async function setName(name: string | null): Promise<Memory> {
  if (inTauri) return invoke("set_name", { name });
  return (sampleMemory = { ...sampleMemory, name });
}

export async function addFact(text: string): Promise<Memory> {
  if (inTauri) return invoke("add_fact", { text });
  return (sampleMemory = { ...sampleMemory, facts: [{ id: Date.now(), text, created_at: Date.now() / 1000 }, ...sampleMemory.facts] });
}

export async function updateFact(id: number, text: string): Promise<Memory> {
  if (inTauri) return invoke("update_fact", { id, text });
  return (sampleMemory = { ...sampleMemory, facts: sampleMemory.facts.map((f) => (f.id === id ? { ...f, text } : f)) });
}

export async function deleteFact(id: number): Promise<Memory> {
  if (inTauri) return invoke("delete_fact", { id });
  return (sampleMemory = { ...sampleMemory, facts: sampleMemory.facts.filter((f) => f.id !== id) });
}

export async function resetMemory(): Promise<Memory> {
  if (inTauri) return invoke("reset_memory");
  return (sampleMemory = { name: null, facts: [], stored_in: null });
}

export async function importOldMemory(name: string | null, facts: string[]): Promise<Memory> {
  return inTauri ? invoke("import_old_memory", { name, facts }) : sampleMemory;
}

export type BrainIntent =
  | { kind: "job"; job: string; reply: string }
  | { kind: "learn"; fact: string; reply: string }
  | { kind: "name"; name: string; reply: string }
  | { kind: "chat"; reply: string };

/** Asks the local AI model. Null means it isn't available; use the built-in rules.
 *  Facts and names the model picks up are checked and stored by the backend. */
export async function askPip(text: string): Promise<BrainIntent | null> {
  return inTauri ? invoke("ask_pip", { text }) : null;
}

export async function localAiAvailable(): Promise<boolean> {
  return inTauri ? invoke("local_ai_available") : false;
}

export type PlanStep = { item_id: number; file_name: string; folder: string; why: string };
export type Plan = { source: "local_ai" | "rules"; summary: string; steps: PlanStep[]; dropped: string[] };
export type PlanView = { plan: Plan; items: OrganizeItem[]; note: string | null };
export type PlanRun = { batch: number; filed: number; failed: [string, string][] };
export type BatchUndone = { undone: number; failed: [string, string][] };

/** Proposes a plan for Downloads. Moves nothing. */
export async function makePlan(goal: string, useAi: boolean): Promise<PlanView> {
  if (inTauri) return invoke("make_plan", { goal, useAi });
  const steps = sample.filter((s) => !s.sensitive).map((s) => ({ item_id: s.id, file_name: s.file_name, folder: s.destination.split("/").slice(1).join("/"), why: "Pip's suggestion" }));
  return { plan: { source: "rules", summary: `File ${steps.length} items where Pip suggests.`, steps, dropped: [] }, items: sample, note: useAi ? "Pip's AI isn't running on this computer, so this plan uses Pip's suggestions." : null };
}

/** Runs the plan steps the user kept, by item ID. */
export async function runPlan(itemIds: number[]): Promise<PlanRun> {
  return inTauri ? invoke("run_plan", { itemIds }) : { batch: 1, filed: itemIds.length, failed: [] };
}

/** Closes the plan on screen without doing anything; its approval can't be used after. */
export async function cancelPlan(): Promise<void> {
  if (inTauri) await invoke("cancel_plan");
}

export async function undoPlan(batch: number): Promise<BatchUndone> {
  return inTauri ? invoke("undo_plan", { batch }) : { undone: 1, failed: [] };
}

export type PipContext = { lines: string[] };

/** Things Pip can say about this computer, from measured data only. */
export async function pipContext(): Promise<PipContext> {
  return inTauri ? invoke("pip_context") : { lines: ["3 files in Downloads to sort."] };
}

/** The desktop Pip window's options. Off unless the user turns it on. */
export type PipWindow = { enabled: boolean; on_top: boolean; quiet: boolean; hidden_until: number };

export async function getPipWindow(): Promise<PipWindow | null> {
  return inTauri ? invoke("get_pip_window") : null;
}

export async function setPipWindow(p: Omit<PipWindow, "hidden_until">): Promise<PipWindow> {
  return invoke("set_pip_window", { enabled: p.enabled, onTop: p.on_top, quiet: p.quiet });
}

export async function pipOpenMain(): Promise<void> {
  if (inTauri) await invoke("pip_open_main");
}

export async function pipHideForHour(): Promise<void> {
  if (inTauri) await invoke("pip_hide_for_hour");
}

export async function pipMoveAside(): Promise<void> {
  if (inTauri) await invoke("pip_move_aside");
}

export async function showPipNow(): Promise<void> {
  if (inTauri) await invoke("show_pip_now");
}

export async function onPipWindowChanged(cb: (p: PipWindow) => void): Promise<() => void> {
  if (!inTauri) return () => {};
  return listen<PipWindow>("pip://window", (e) => cb(e.payload));
}
