import { FormEvent, useEffect, useRef, useState } from "react";
import { applySuggestion, scanDownloads, Status, Suggestion, systemStatus, undoLast } from "./api";
import { Job, loadMemory, Memory, saveMemory, understand } from "./brain";
import { Mood, PipStage, Quality } from "./pip/Pip";
import "./App.css";

type ChatLine = { from: "pip" | "me"; text: string };

const JOBS: { id: Job; label: string; ready: boolean }[] = [
  { id: "files", label: "Tidy my downloads", ready: true },
  { id: "speed", label: "Check my computer", ready: true },
  { id: "storage", label: "Free up space", ready: false },
  { id: "fixes", label: "Fix problems", ready: false },
  { id: "scan", label: "Scan for viruses", ready: false },
];

export default function App() {
  const [memory, setMemory] = useState<Memory>(loadMemory);
  const [mood, setMood] = useState<Mood>("idle");
  const [quality, setQuality] = useState<Quality>("hd");
  const [speech, setSpeech] = useState(
    memory.name ? `Welcome back, ${memory.name}! What should we do?` : "Hi! I'm Pip. I keep your computer tidy, fast and safe.",
  );
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [status, setStatus] = useState<Status | null>(null);
  const [chat, setChat] = useState<ChatLine[]>([]);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const happyTimer = useRef<number | undefined>(undefined);

  useEffect(() => saveMemory(memory), [memory]);
  useEffect(() => () => window.clearTimeout(happyTimer.current), []);

  function say(text: string, next: Mood = "talk") {
    setSpeech(text);
    setMood(next);
    window.clearTimeout(happyTimer.current);
    happyTimer.current = window.setTimeout(() => setMood("idle"), next === "happy" ? 2500 : 1800);
  }

  async function runJob(job: Job) {
    const def = JOBS.find((j) => j.id === job)!;
    if (!def.ready) return say(`"${def.label}" is coming in the next version. I'm learning it now!`);
    setBusy(true);
    setMood("work");
    try {
      if (job === "files") {
        setSpeech("Let me peek in your Downloads…");
        const found = await scanDownloads();
        setSuggestions(found);
        const secret = found.filter((s) => s.sensitive).length;
        say(
          found.length === 0
            ? "Your Downloads folder is already tidy!"
            : `I found ${found.length} files and know where each one goes.` +
                (secret ? ` ${secret} look private, so they stay on this computer.` : "") +
                " Approve the ones you like.",
        );
      } else if (job === "speed") {
        setSpeech("Checking how your computer is doing…");
        const s = await systemStatus();
        setStatus(s);
        const disk = s.disks[0];
        say(
          `Health score ${s.health_score}. ` +
            (disk ? `${disk.free_gb} GB free on ${disk.name || "your main disk"}. ` : "") +
            `Memory is ${Math.round(s.memory_used_pct)}% used` +
            (s.top_apps[0] ? `, mostly by ${s.top_apps[0].name}.` : "."),
        );
      }
    } catch (e) {
      say(`Oops, something went wrong: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  async function approve(s: Suggestion) {
    setMood("work");
    try {
      await applySuggestion(s.path);
      setSuggestions((list) => list.filter((x) => x.path !== s.path));
      say(`Filed ${s.file_name} in ${s.destination}.`, "happy");
    } catch (e) {
      say(`I couldn't move that one: ${String(e)}`);
    }
  }

  async function undo() {
    const back = await undoLast();
    say(back ? "Done, I put it back where it was." : "There's nothing to undo yet.");
  }

  function send(e: FormEvent) {
    e.preventDefault();
    const text = draft.trim();
    if (!text) return;
    setDraft("");
    const intent = understand(text);
    setChat((c) => [...c, { from: "me", text }, { from: "pip", text: intent.reply }]);
    if (intent.kind === "name") setMemory((m) => ({ ...m, name: intent.name, facts: [`Likes to be called ${intent.name}`, ...m.facts] }));
    if (intent.kind === "learn") setMemory((m) => ({ ...m, facts: [intent.fact, ...m.facts.filter((f) => f !== intent.fact)] }));
    say(intent.reply);
    if (intent.kind === "job") runJob(intent.job);
  }

  return (
    <div className="app">
      <header className="top">
        <h1>
          Tidyelp <span>with Pip</span>
        </h1>
        <label className="quality">
          Graphics
          <select value={quality} onChange={(e) => setQuality(e.target.value as Quality)}>
            <option value="hd">High definition</option>
            <option value="low">Battery saver</option>
          </select>
        </label>
      </header>

      <main className="layout">
        <section className="stage" aria-label="Pip">
          <p className="bubble" aria-live="polite">
            {speech}
          </p>
          <div className="canvas">
            <PipStage mood={mood} quality={quality} />
          </div>
        </section>

        <aside className="side">
          <div className="card">
            <h2>Ask Pip to</h2>
            <div className="jobs">
              {JOBS.map((j) => (
                <button key={j.id} type="button" disabled={busy} onClick={() => runJob(j.id)} className={j.ready ? "" : "soon"}>
                  {j.label}
                  {!j.ready && <small>soon</small>}
                </button>
              ))}
            </div>
          </div>

          {suggestions.length > 0 && (
            <div className="card">
              <h2>Where your files go</h2>
              <ul className="list">
                {suggestions.map((s) => (
                  <li key={s.path}>
                    <div>
                      <strong>{s.file_name}</strong>
                      <span>
                        {s.destination} · {s.reason}
                      </span>
                      {s.sensitive && <em>Private: stays on this computer</em>}
                    </div>
                    <button type="button" onClick={() => approve(s)}>
                      Approve
                    </button>
                  </li>
                ))}
              </ul>
              <button type="button" className="link" onClick={undo}>
                Undo last move
              </button>
            </div>
          )}

          {status && (
            <div className="card">
              <h2>Computer health</h2>
              <p className="score">{status.health_score}</p>
              <ul className="facts">
                {status.disks.map((d) => (
                  <li key={d.mount}>
                    {d.mount}: {d.free_gb} of {d.total_gb} GB free
                  </li>
                ))}
                <li>Memory used: {Math.round(status.memory_used_pct)}%</li>
                <li>Processor used: {Math.round(status.cpu_used_pct)}%</li>
              </ul>
            </div>
          )}

          <div className="card chat">
            <h2>Talk to Pip</h2>
            <div className="lines">
              {chat.map((l, i) => (
                <p key={i} className={l.from}>
                  {l.text}
                </p>
              ))}
            </div>
            <form onSubmit={send}>
              <label htmlFor="msg" className="sr">
                Message Pip
              </label>
              <input id="msg" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Try: my laptop is slow" />
              <button type="submit">Send</button>
            </form>
          </div>

          {memory.facts.length > 0 && (
            <div className="card">
              <h2>What Pip remembers</h2>
              <ul className="facts">
                {memory.facts.map((f) => (
                  <li key={f}>{f}</li>
                ))}
              </ul>
            </div>
          )}
        </aside>
      </main>
    </div>
  );
}
