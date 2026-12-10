import { FormEvent, useEffect, useRef, useState } from "react";
import {
  applyFix, fileItem, fileName, findProblems, gb, OrganizeItem, Problem, scanDownloads, scanForViruses, Status, SpaceView,
  storageReport, systemStatus, trashItems, undoLast, undoEntry, history, Entry, DigestSettings, getDigestSettings,
  setDigestSettings, sendDigestNow, askPip, localAiAvailable, Memory, getMemory, setName, addFact, updateFact, deleteFact,
  resetMemory, importOldMemory, Undone,
} from "./api";
import { clearOldMemory, fromModel, Job, readOldMemory, understand } from "./brain";
import { Choice, initialChoice, withoutTrashed } from "./cleanup";
import { HistoryPanel, MemoryPanel, SpacePanel } from "./panels";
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
  const [memory, setMemory] = useState<Memory>({ name: null, facts: [], stored_in: null });
  const [mood, setMood] = useState<Mood>("idle");
  const [quality, setQuality] = useState<Quality>("hd");
  const [speech, setSpeech] = useState("Hi! I'm Pip. I keep your computer tidy, fast and safe.");
  const [suggestions, setSuggestions] = useState<OrganizeItem[]>([]);
  const [status, setStatus] = useState<Status | null>(null);
  const [space, setSpace] = useState<SpaceView | null>(null);
  const [choice, setChoice] = useState<Choice>({ keep: {}, trash: new Set() });
  const [entries, setEntries] = useState<Entry[]>([]);
  const [problems, setProblems] = useState<Problem[] | null>(null);
  const [chat, setChat] = useState<ChatLine[]>([]);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const happyTimer = useRef<number | undefined>(undefined);

  const [digest, setDigest] = useState<DigestSettings | null>(null);
  const [localAi, setLocalAi] = useState(false);
  const [thinking, setThinking] = useState(false);

  useEffect(() => {
    getDigestSettings().then(setDigest).catch(() => setDigest(null));
    localAiAvailable().then(setLocalAi).catch(() => setLocalAi(false));
    refreshHistory();
    // Move memory that older versions kept in the window into the database, once.
    const old = readOldMemory();
    const load = old ? importOldMemory(old.name, old.facts).then((m) => (clearOldMemory(), m)) : getMemory();
    load
      .then((m) => {
        setMemory(m);
        if (m.name) setSpeech(`Welcome back, ${m.name}! What should we do?`);
      })
      .catch(() => {});
  }, []);

  function refreshHistory() {
    history().then(setEntries).catch(() => {});
  }

  async function changeMemory(change: Promise<Memory>) {
    try {
      setMemory(await change);
    } catch (e) {
      say(String(e));
    }
  }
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
        setChoice(initialChoice(r));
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

  async function approve(s: OrganizeItem) {
    setMood("work");
    try {
      await fileItem(s.id);
      setSuggestions((list) => list.filter((x) => x.id !== s.id));
      say(`Filed ${s.file_name} in ${s.destination}.`, "happy");
    } catch (e) {
      say(`I couldn't move that one: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function cleanUp() {
    if (!space || choice.trash.size === 0) return;
    setBusy(true);
    setMood("work");
    try {
      const ids = [...choice.trash];
      const out = await trashItems(ids);
      const view = withoutTrashed(space, new Set(ids));
      setSpace(view);
      setChoice(initialChoice(view));
      const skipped = out.skipped.length ? ` I left ${out.skipped.length} alone: ${out.skipped.map(([n, why]) => `${n} (${why})`).join(", ")}.` : "";
      say(
        out.moved > 0
          ? `I moved ${out.moved} file${out.moved === 1 ? "" : "s"} (${gb(out.moved_bytes)}) to the Trash. Empty the Trash to get that space back.${skipped}`
          : `Nothing was moved.${skipped}`,
        out.moved > 0 ? "happy" : "talk",
      );
      if (out.skipped.length) setSpace(await storageReport().then((v) => (setChoice(initialChoice(v)), v)));
    } catch (e) {
      say(`I couldn't clean up: ${String(e)}`);
    } finally {
      setBusy(false);
      refreshHistory();
    }
  }

  function explainUndo(u: Undone | null) {
    if (!u) return say("There's nothing to undo yet.");
    if (u.how_to) return say(u.how_to);
    say("Done, I put it back where it was.", "happy");
  }

  async function undoOne(e: Entry) {
    try {
      explainUndo(await undoEntry(e.id));
    } catch (err) {
      say(`I couldn't undo that: ${String(err)}`);
    } finally {
      refreshHistory();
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
    } finally {
      refreshHistory();
    }
  }

  async function updateDigest(enabled: boolean, time: string) {
    try {
      setDigest(await setDigestSettings(enabled, time));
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
    try {
      explainUndo(await undoLast());
    } catch (e) {
      say(`I couldn't undo that: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function send(e: FormEvent) {
    e.preventDefault();
    const text = draft.trim();
    if (!text || thinking) return;
    setDraft("");
    setChat((c) => [...c, { from: "me", text }]);
    let intent = understand(text);
    let usedModel = false;
    if (localAi) {
      setThinking(true);
      setMood("talk");
      setSpeech("Hmm, let me think…");
      try {
        const answer = await askPip(text);
        if (answer) {
          usedModel = true;
          intent = fromModel(answer);
          // The backend already checked and stored anything the model learned.
          if (answer.kind === "learn" || answer.kind === "name") getMemory().then(setMemory).catch(() => {});
        }
      } catch {
        /* keep the rules' answer */
      } finally {
        setThinking(false);
      }
    }
    setChat((c) => [...c, { from: "pip", text: intent.reply }]);
    if (!usedModel && intent.kind === "name") changeMemory(setName(intent.name));
    if (!usedModel && intent.kind === "learn") changeMemory(addFact(intent.fact));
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
                  <li key={s.id}>
                    <div>
                      <strong>{s.file_name}</strong>
                      <span>
                        {s.destination} · {s.reason}
                      </span>
                      {s.sensitive && <em>Looks private: check where it should go</em>}
                      {s.syncs_to && <em className="sync">This folder syncs to {s.syncs_to}</em>}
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

          {space && <SpacePanel view={space} choice={choice} setChoice={setChoice} onTrash={cleanUp} busy={busy} />}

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

          <HistoryPanel entries={entries} onUndo={undoOne} busy={busy} />

          <MemoryPanel
            key={memory.name ?? ""}
            memory={memory}
            onName={(n) => changeMemory(setName(n))}
            onAdd={(t) => changeMemory(addFact(t))}
            onEdit={(id, t) => changeMemory(updateFact(id, t))}
            onDelete={(id) => changeMemory(deleteFact(id))}
            onReset={() => changeMemory(resetMemory())}
          />
        </aside>
      </main>
    </div>
  );
}
