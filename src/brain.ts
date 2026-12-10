// Pip's first "brain": matches what the user says to a job, and remembers
// preferences on this computer. The AI model (local or cloud, user's choice)
// replaces `understand` later; the shape of `Intent` stays the same.

export type Job = "files" | "storage" | "speed" | "scan" | "fixes";
export type Intent =
  | { kind: "job"; job: Job; reply: string }
  | { kind: "learn"; fact: string; reply: string }
  | { kind: "name"; name: string; reply: string }
  | { kind: "unknown"; reply: string };

export function understand(text: string): Intent {
  const q = text.toLowerCase();
  const name = q.match(/call me (\p{L}+)/u);
  if (name) {
    const n = name[1][0].toUpperCase() + name[1].slice(1);
    return { kind: "name", name: n, reply: `Nice to meet you, ${n}! I'll remember that.` };
  }
  if (/slow|speed|fast|lag/.test(q)) return { kind: "job", job: "speed", reply: "Let's make it faster. Watch me!" };
  if (/space|storage|full|disk/.test(q)) return { kind: "job", job: "storage", reply: "I'll find what's taking up room." };
  if (/download|file|organi|mess|document/.test(q)) return { kind: "job", job: "files", reply: "On it. I'll look at your new files." };
  if (/virus|scan|safe|hack|malware/.test(q)) return { kind: "job", job: "scan", reply: "Let's make sure you're safe." };
  if (/fix|error|crash|wifi|problem|broken/.test(q)) return { kind: "job", job: "fixes", reply: "Let me look for problems." };
  if (/quiet|less|busy|don.?t (bother|notify)/.test(q))
    return { kind: "learn", fact: "Prefers fewer pop-ups", reply: "Got it. I'll save things for your morning update." };
  return { kind: "unknown", reply: "I'm still learning that one. I can tidy files, free space, speed things up, fix problems and scan for viruses." };
}

import type { BrainIntent } from "./api";

const JOB_IDS: Job[] = ["files", "storage", "speed", "scan", "fixes"];

/** Turns the AI model's answer into the same shape the rules produce. */
export function fromModel(i: BrainIntent): Intent {
  if (i.kind === "job" && (JOB_IDS as string[]).includes(i.job)) return { kind: "job", job: i.job as Job, reply: i.reply };
  if (i.kind === "learn") return { kind: "learn", fact: i.fact, reply: i.reply };
  if (i.kind === "name") return { kind: "name", name: i.name, reply: i.reply };
  return { kind: "unknown", reply: i.reply };
}

const OLD_KEY = "tidyelp.memory.v1";

/** What earlier versions kept in the window's local storage, so it can be
 *  moved into the database once. Returns null if there is nothing. */
export function readOldMemory(): { name: string | null; facts: string[] } | null {
  try {
    const m = JSON.parse(localStorage.getItem(OLD_KEY) ?? "");
    if (m && Array.isArray(m.facts)) return { name: typeof m.name === "string" ? m.name : null, facts: m.facts.filter((f: unknown) => typeof f === "string") };
  } catch {
    /* nothing stored */
  }
  return null;
}

export function clearOldMemory() {
  localStorage.removeItem(OLD_KEY);
}
