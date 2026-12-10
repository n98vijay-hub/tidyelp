import { FormEvent, useEffect, useRef, useState } from "react";
import {
  applyFix, applySuggestion, fileName, findProblems, gb, Problem, scanDownloads, scanForViruses, Status, StorageReport,
  storageReport, Suggestion, systemStatus, trashFiles, undoLast, DigestSettings, getDigestSettings, setDigestSettings,
  sendDigestNow, askPip, localAiAvailable,
} from "./api";
import { DEFAULT_MODEL, fromModel, Job, loadMemory, Memory, saveMemory, understand } from "./brain";
import { Mood, PipStage, Quality } from "./pip/Pip";
import "./App.css";

type ChatLine = { from: "pip" | "me"; text: string };

const JOBS: { id: Job; label: string; ready: boolean }[] = [
  { id: "files", label: "Tidy my downloads", ready: true },
  { id: "speed", label: "Check my computer", ready: true },
  { id: "storage", label: "Free up space", ready: true },
  { id: "fixes", label: "Fix problems", ready: true },
  { id: "scan", label: "Scan for viruses", ready: true },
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
  const [space, setSpace] = useState<StorageReport | null>(null);
  const [problems, setProblems] = useState<Problem[] | null>(null);
  const [chat, setChat] = useState<ChatLine[]>([]);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const happyTimer = useRef<number | undefined>(undefined);

  const [digest, setDigest] = useState<DigestSettings | null>(null);
  const [localAi, setLocalAi] = useState(false);
  const [thinking, setThinking] = useState(false);

  useEffect(() => saveMemory(memory), [memory]);
  useEffect(() => {
    getDigestSettings().then(setDigest).catch(() => setDigest(null));
    localAiAvailable().then(setLocalAi).catch(() => setLocalAi(false));
  }, []);
  // Keep the name Pip uses in the morning update in step with what Pip learned.
  useEffect(() => {
    if (digest && memory.name && digest.name !== memory.name) {
      setDigestSettings(digest.enabled, digest.time, memory.name).then(setDigest).catch(() => {});
    }
  }, [memory.name, digest]);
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
                (secret ? ` ${secret} look private, so please check where they should go.` : "") +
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
      } else if (job === "storage") {
        setSpeech("Let me see what's taking up your space…");
        const r = await storageReport();
        setSpace(r);
        const total = r.duplicate_bytes + r.installer_bytes;
        say(
          total > 0
            ? `I found ${gb(total)} of duplicates and old installers. Anything you remove goes to the Trash, so you can get it back. The space comes back when you empty the Trash.`
            : "No duplicates or old installers. I listed your biggest files in case you want to look.",
        );
      } else if (job === "fixes") {
        setSpeech("Reading how your computer is doing…");
        const p = await findProblems();
        setProblems(p);
        say(p.length ? `I found ${p.length} thing${p.length > 1 ? "s" : ""} to look at. I'll ask before fixing anything.` : "No problems found. Your computer looks healthy!", p.length ? "talk" : "happy");
      } else if (job === "scan") {
        setSpeech("Scanning the files you downloaded this week…");
        const r = await scanForViruses();
        if (r.result === "clean") say(`All clean! ${r.engine} checked ${r.files} recent download${r.files === 1 ? "" : "s"}.`, "happy");
        else if (r.result === "threats") say(`${r.engine} flagged ${r.found.map(fileName).join(", ")}. Don't open ${r.found.length > 1 ? "them" : "it"}. Your antivirus can quarantine it.`);
        else if (r.result === "no_engine") say(r.hint);
        else say(`The scan didn't finish: ${r.message}`);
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

  async function cleanUp() {
    if (!space) return;
    const paths = [...space.duplicates.flatMap((d) => d.extra.map((f) => f.path)), ...space.old_installers.map((f) => f.path)];
    if (paths.length === 0) return;
    setMood("work");
    try {
      const freed = await trashFiles(paths);
      setSpace({ ...space, duplicates: [], old_installers: [], duplicate_bytes: 0, installer_bytes: 0 });
      say(`Done! I moved ${gb(freed)} to the Trash. Empty the Trash to get that space back, or restore anything you need from it.`, "happy");
    } catch (e) {
      say(`I couldn't clean up: ${String(e)}`);
    }
  }

  async function fix(p: Problem) {
    if (!p.fix) return;
    if (p.fix === "free_space") return runJob("storage");
    setMood("work");
    try {
      const freed = await applyFix(p.fix);
      setProblems((list) => (list ?? []).filter((x) => x.id !== p.id));
      say(`Done! I moved ${gb(freed)} of old temporary files to the Trash. Empty the Trash to get the space back.`, "happy");
    } catch (e) {
      say(`That fix didn't work: ${String(e)}`);
    }
  }

  async function updateDigest(enabled: boolean, time: string) {
    try {
      setDigest(await setDigestSettings(enabled, time, memory.name));
    } catch (e) {
      say(String(e));
    }
  }

  async function previewDigest() {
    try {
      const d = await sendDigestNow();
      say(`Sent! It says: "${d.title}. ${d.body}"`, "happy");
    } catch (e) {
      say(`I couldn't send it: ${String(e)}`);
    }
  }

  async function undo() {
    const back = await undoLast();
    say(back ? "Done, I put it back where it was." : "There's nothing to undo yet.");
  }

  async function send(e: FormEvent) {
    e.preventDefault();
    const text = draft.trim();
    if (!text || thinking) return;
    setDraft("");
    setChat((c) => [...c, { from: "me", text }]);
    let intent = understand(text);
    if (localAi) {
      setThinking(true);
      setMood("talk");
      setSpeech("Hmm, let me think…");
      try {
        const answer = await askPip(text, DEFAULT_MODEL, memory.name, memory.facts);
        if (answer) intent = fromModel(answer);
      } catch {
        /* keep the rules' answer */
      } finally {
        setThinking(false);
      }
    }
    setChat((c) => [...c, { from: "pip", text: intent.reply }]);
    if (intent.kind === "name") setMemory((m) => ({ ...m, name: intent.name, facts: [`Likes to be called ${intent.name}`, ...m.facts] }));
    if (intent.kind === "learn") setMemory((m) => ({ ...m, facts: [intent.fact, ...m.facts.filter((f) => f !== intent.fact)].slice(0, 30) }));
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
                      {s.sensitive && <em>Looks private: check where it should go</em>}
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

          {space && (
            <div className="card">
              <h2>Free up space</h2>
              <ul className="facts">
                <li>Duplicate copies: {space.duplicates.reduce((n, d) => n + d.extra.length, 0)} files, {gb(space.duplicate_bytes)}</li>
                <li>Old installers in Downloads: {space.old_installers.length} files, {gb(space.installer_bytes)}</li>
              </ul>
              {space.duplicate_bytes + space.installer_bytes > 0 && (
                <button type="button" className="primary" onClick={cleanUp}>
                  Move {gb(space.duplicate_bytes + space.installer_bytes)} to the Trash
                </button>
              )}
              {space.large_files.length > 0 && (
                <>
                  <h3>Biggest files</h3>
                  <ul className="facts">
                    {space.large_files.slice(0, 5).map((f) => (
                      <li key={f.path}>
                        {fileName(f.path)}: {gb(f.size)}
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </div>
          )}

          {problems && problems.length > 0 && (
            <div className="card">
              <h2>Problems Pip found</h2>
              <ul className="list">
                {problems.map((p) => (
                  <li key={p.id}>
                    <div>
                      <strong>{p.title}</strong>
                      <span>{p.why}</span>
                    </div>
                    {p.fix && (
                      <button type="button" onClick={() => fix(p)}>
                        {p.fix === "free_space" ? "Show me" : "Fix it"}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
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
            <p className="hint">
              {localAi
                ? "Pip's AI is running on this computer. Nothing you say leaves it."
                : "Pip understands simple requests. For full conversations, install Ollama and run: ollama pull llama3.2"}
            </p>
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

          {digest && (
            <div className="card">
              <h2>Morning update</h2>
              <label className="row">
                <input type="checkbox" checked={digest.enabled} onChange={(e) => updateDigest(e.target.checked, digest.time)} />
                Send me a summary every morning
              </label>
              <label className="row">
                At
                <input type="time" value={digest.time} onChange={(e) => e.target.value && updateDigest(digest.enabled, e.target.value)} />
              </label>
              <button type="button" className="link" onClick={previewDigest}>
                Send me one now
              </button>
            </div>
          )}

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
