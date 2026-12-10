import { FormEvent, useEffect, useState } from "react";
import { Mood, PipStage } from "../src/pip/Pip";
import "./site.css";

const FEATURES = [
  { title: "Sorts every file", body: "Pip reads what each download really is, a tax form, a receipt, a work file, and puts it in the right folder with a clear name. You approve, and Pip learns your way." },
  { title: "Guards private papers", body: "Social Security cards, passports and IDs are spotted and locked away. They never leave your computer, even if you turn on cloud AI." },
  { title: "Frees up space", body: "Duplicates, old installers and leftover junk go to the Trash, so you can always get them back." },
  { title: "Speeds things up", body: "Pip finds the apps slowing down your startup and the programs eating memory, and tells you in plain words." },
  { title: "Fixes problems", body: "Stuck updates, Wi-Fi drops, crashing apps. Pip explains what's wrong and fixes it with your OK, making a restore point first." },
  { title: "Keeps you safe", body: "Works with Microsoft Defender on Windows and ClamAV on Mac to scan new downloads." },
];

const LINES = [
  "Hi! I'm Pip. I keep your computer tidy, fast and safe.",
  "I filed 16 new downloads while you were away.",
  "That SSN scan? Locked in your private vault.",
  "I freed 20 GB. It's all in the Trash if you want it back.",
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
          <p>Tidyelp is an app for Windows and Mac. Pip sorts your files, frees up space, fixes problems and learns how you like things, so you never have to.</p>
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
      </section>

      <section id="privacy" className="section band">
        <h2>Private by default</h2>
        <p>Pip's AI runs on your own computer. You can turn on cloud AI for tricky files, but private documents are always handled on your device. Every move Pip makes can be undone, and nothing is ever deleted for good without you.</p>
      </section>

      <section id="pricing" className="section">
        <h2>Simple pricing</h2>
        <div className="price">
          <p className="amount">From $5<span> a month</span></p>
          <ul>
            <li>Pip on your computer, always on</li>
            <li>File sorting, cleanup, speed and fixes</li>
            <li>Private vault for your documents</li>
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
