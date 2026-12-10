import { FormEvent, useEffect, useState } from "react";
import { Mood, PipStage } from "../src/pip/Pip";
import "./site.css";

const FEATURES = [
  { title: "Sorts your downloads", body: "Pip looks at each new download, suggests a folder for it, like Finance/Taxes or Pictures, and explains why. Nothing moves until you approve it." },
  { title: "Spots private papers", body: "Files that look like they hold a Social Security number or mention a passport or driver's license are flagged, so you can decide where they belong. Pip's AI runs on your computer." },
  { title: "Frees up space", body: "Pip finds exact duplicate files, old installers and your biggest files. You choose what goes, and it goes to the Trash, so you can get it back." },
  { title: "Checks your computer", body: "Disk space, memory, processor use and the apps using the most memory, explained in plain words." },
  { title: "Finds simple problems", body: "A nearly full disk, memory pressure, or piles of old temporary files. Pip explains each one and asks before fixing anything." },
  { title: "Scans new downloads", body: "Pip asks your computer's own antivirus, Microsoft Defender on Windows or ClamAV if you install it on Mac, to check this week's downloads. Pip reports what it finds and never deletes anything." },
];

const ROADMAP = "Coming later: a full history with undo, reading PDFs and Word files, a download safety guard, and Pip planning bigger cleanups for you to approve.";

const LINES = [
  "Hi! I'm Pip. I keep your computer tidy, fast and safe.",
  "I found 16 new downloads. Want to see where I'd put them?",
  "That file looks private. Where should it live?",
  "I found 20 GB of duplicates. You pick what goes to the Trash.",
];

function EarlyAccess() {
  const [email, setEmail] = useState("");
  const [website, setWebsite] = useState("");
  const [state, setState] = useState<"idle" | "sending" | "done" | "error">("idle");
  const [error, setError] = useState("");

  async function submit(e: FormEvent) {
    e.preventDefault();
    setState("sending");
    try {
      const res = await fetch("/api/waitlist", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email, website }),
      });
      const body = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(body.error || "Something went wrong. Please try again.");
      setState("done");
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setState("error");
    }
  }

  if (state === "done") return <p className="joined">You're on the list! Pip will email you when Tidyelp is ready.</p>;
  return (
    <form className="signup" onSubmit={submit}>
      <label htmlFor="email">Get early access</label>
      <div>
        <input id="email" type="email" required placeholder="you@example.com" value={email} onChange={(e) => setEmail(e.target.value)} />
        <button type="submit" className="btn primary" disabled={state === "sending"}>
          {state === "sending" ? "Joining…" : "Join the list"}
        </button>
      </div>
      <input className="trap" tabIndex={-1} autoComplete="off" aria-hidden="true" value={website} onChange={(e) => setWebsite(e.target.value)} name="website" />
      {state === "error" && <p className="err" role="alert">{error}</p>}
      <p className="small">We'll only use your email to tell you about Tidyelp.</p>
    </form>
  );
}

export default function Site() {
  const [line, setLine] = useState(0);
  const [mood, setMood] = useState<Mood>("talk");
  useEffect(() => {
    const id = window.setInterval(() => {
      setLine((l) => (l + 1) % LINES.length);
      setMood((m) => (m === "work" ? "happy" : m === "happy" ? "talk" : "work"));
    }, 3200);
    return () => window.clearInterval(id);
  }, []);

  return (
    <div className="site">
      <header className="nav">
        <a className="brand" href="#top">Tidyelp</a>
        <nav aria-label="Sections">
          <a href="#features">Features</a>
          <a href="#privacy">Privacy</a>
          <a href="#pricing">Pricing</a>
        </nav>
      </header>

      <section className="hero" id="top">
        <div className="hero-text">
          <h1>Meet Pip. Your computer's tidy little helper.</h1>
          <p>Tidyelp is an app for Windows and Mac. Pip sorts your downloads, finds space you can free, checks how your computer is doing and explains it in plain words. Nothing changes until you say yes.</p>
          <div className="ctas">
            <a className="btn primary" href="#join">Get early access</a>
            <a className="btn" href="#features">See what Pip does</a>
          </div>
          <p className="small">Windows and Mac. Coming soon.</p>
        </div>
        <div className="hero-pip">
          <p className="bubble" aria-live="polite">{LINES[line]}</p>
          <div className="pip-canvas">
            <PipStage mood={mood} quality="low" />
          </div>
        </div>
      </section>

      <section id="features" className="section">
        <h2>One helper for your whole computer</h2>
        <div className="grid">
          {FEATURES.map((f) => (
            <article key={f.title} className="feature">
              <h3>{f.title}</h3>
              <p>{f.body}</p>
            </article>
          ))}
        </div>
        <p className="small">{ROADMAP}</p>
      </section>

      <section id="privacy" className="section band">
        <h2>Private by default</h2>
        <p>Pip's AI runs on your own computer through Ollama, if you install it, and nothing you say to Pip leaves your computer. Tidyelp doesn't upload your files. Pip asks before moving anything, never overwrites a file, and cleanup goes to the Trash instead of being deleted.</p>
      </section>

      <section id="pricing" className="section">
        <h2>Simple pricing</h2>
        <div className="price">
          <p className="amount">From $5<span> a month</span></p>
          <ul>
            <li>Pip on your computer</li>
            <li>File sorting, space cleanup, health checks and simple fixes</li>
                        <li>A morning update on your desktop</li>
          </ul>
          <p className="small">Final pricing will be announced at launch.</p>
        </div>
        <div id="join">
          <EarlyAccess />
        </div>
      </section>

      <footer className="foot">
        <p>© 2026 Tidyelp</p>
      </footer>
    </div>
  );
}
