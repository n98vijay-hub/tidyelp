// Early access signups from the website. Each email is saved as one file in a
// PRIVATE Vercel Blob store, named by a hash of the address so repeats don't
// duplicate. Connect a private Blob store to the project for this to work.
import { put } from "@vercel/blob";
import { createHash } from "node:crypto";

const EMAIL = /^[^\s@]{1,64}@[^\s@]{1,190}\.[^\s@]{2,24}$/;

// Rate limits. These live in this server instance's memory, so they slow down
// one abuser hitting one instance; they are not a hard global limit. The hard
// limit is a Vercel Firewall rule on /api/waitlist (see README).
const WINDOW_MS = 10 * 60 * 1000;
const PER_CLIENT = 5; // signups per client per 10 minutes
const PER_INSTANCE = 200; // all signups through this instance per 10 minutes
const hits = new Map<string, number[]>();
let instanceHits: number[] = [];

function recent(times: number[], now: number) {
  return times.filter((t) => now - t < WINDOW_MS);
}

/** True if this request should be refused. Keys are hashed, so raw IPs aren't kept. */
export function limited(clientKey: string, now = Date.now()): boolean {
  instanceHits = recent(instanceHits, now);
  const mine = recent(hits.get(clientKey) ?? [], now);
  if (mine.length >= PER_CLIENT || instanceHits.length >= PER_INSTANCE) {
    hits.set(clientKey, mine);
    return true;
  }
  mine.push(now);
  hits.set(clientKey, mine);
  instanceHits.push(now);
  if (hits.size > 10_000) {
    for (const [k, v] of hits) if (recent(v, now).length === 0) hits.delete(k);
  }
  return false;
}

function clientKey(request: Request): string {
  const ip = request.headers.get("x-real-ip") ?? request.headers.get("x-forwarded-for")?.split(",")[0]?.trim() ?? "unknown";
  return createHash("sha256").update(ip).digest("hex").slice(0, 32);
}

function json(status: number, body: unknown) {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", "Cache-Control": "no-store" } });
}

export async function POST(request: Request) {
  if (!process.env.BLOB_STORE_ID && !process.env.BLOB_READ_WRITE_TOKEN) {
    return json(503, { error: "Signups aren't open yet. Please try again soon." });
  }
  if (limited(clientKey(request))) {
    return json(429, { error: "Too many tries. Please wait a few minutes and try again." });
  }
  let data: { email?: unknown; website?: unknown };
  try {
    const text = await request.text();
    if (text.length > 2000) return json(413, { error: "Too long" });
    data = JSON.parse(text);
  } catch {
    return json(400, { error: "Send JSON with an email" });
  }
  // Bots fill the hidden "website" field; people don't. Pretend it worked.
  if (typeof data.website === "string" && data.website.trim() !== "") return json(200, { ok: true });

  const email = typeof data.email === "string" ? data.email.trim().toLowerCase() : "";
  if (!EMAIL.test(email)) return json(400, { error: "That email doesn't look right" });

  const id = createHash("sha256").update(email).digest("hex");
  await put(`waitlist/${id}.json`, JSON.stringify({ email, joinedAt: new Date().toISOString() }), {
    access: "private",
    contentType: "application/json",
    addRandomSuffix: false,
    allowOverwrite: true,
  });
  return json(200, { ok: true });
}
