import { DigestSettings, DiskDay, PipWindow } from "./api";
import { seriesByDisk, sparkline, trendText } from "./insights";

export function BackgroundPanel(props: {
  settings: DigestSettings;
  onChange: (s: DigestSettings) => void;
  autostart: boolean | null;
  onAutostart: (on: boolean) => void;
}) {
  const s = props.settings;
  return (
    <div className="card">
      <h2>While Tidyelp runs</h2>
      <label className="row">
        <input type="checkbox" checked={s.watch_downloads} onChange={(e) => props.onChange({ ...s, watch_downloads: e.target.checked })} />
        <span className="grow">Tell me about new downloads (Pip only suggests, nothing moves)</span>
      </label>
      <label className="row">
        <input type="checkbox" checked={s.quiet_enabled} onChange={(e) => props.onChange({ ...s, quiet_enabled: e.target.checked })} />
        Quiet hours: no alerts from
        <input type="time" value={s.quiet_start} onChange={(e) => e.target.value && props.onChange({ ...s, quiet_start: e.target.value })} />
        to
        <input type="time" value={s.quiet_end} onChange={(e) => e.target.value && props.onChange({ ...s, quiet_end: e.target.value })} />
      </label>
      {props.autostart !== null && (
        <label className="row">
          <input type="checkbox" checked={props.autostart} onChange={(e) => props.onAutostart(e.target.checked)} />
          <span className="grow">Start Tidyelp when I log in</span>
        </label>
      )}
      <p className="hint">Closing the window keeps Pip in the tray or menu bar. Use Quit there to stop it.</p>
    </div>
  );
}

export function StorageHistoryPanel(props: { days: DiskDay[] }) {
  const series = seriesByDisk(props.days);
  if (series.length === 0) return null;
  return (
    <div className="card">
      <h2>Free space over time</h2>
      {series.map((s) => (
        <div key={s.mount} className="trend">
          <strong>{s.mount}</strong>
          <svg viewBox="0 0 200 40" role="img" aria-label={`Free space on ${s.mount}: ${trendText(s)}`}>
            <polyline points={sparkline(s, 200, 40)} fill="none" stroke="currentColor" strokeWidth="2" />
          </svg>
          <span>
            {s.points[s.points.length - 1].free_gb} GB free now. {trendText(s)}
          </span>
        </div>
      ))}
    </div>
  );
}

/** The desktop Pip: off by default. It can't touch files; approvals stay in this window. */
export function DesktopPipPanel(props: { value: PipWindow; onChange: (p: PipWindow) => void; onShowNow: () => void }) {
  const p = props.value;
  const hidden = p.enabled && p.hidden_until * 1000 > Date.now();
  return (
    <div className="card">
      <h2>Pip on your desktop</h2>
      <label className="row">
        <input type="checkbox" checked={p.enabled} onChange={(e) => props.onChange({ ...p, enabled: e.target.checked })} />
        <span className="grow">Show a small Pip on my desktop. Pip shows what Tidyelp is doing; anything that changes files still asks you here.</span>
      </label>
      {p.enabled && (
        <>
          <label className="row">
            <input type="checkbox" checked={p.on_top} onChange={(e) => props.onChange({ ...p, on_top: e.target.checked })} />
            <span className="grow">Keep Pip above other windows</span>
          </label>
          <label className="row">
            <input type="checkbox" checked={p.quiet} onChange={(e) => props.onChange({ ...p, quiet: e.target.checked })} />
            <span className="grow">Quiet: no speech bubbles</span>
          </label>
          {hidden && (
            <p className="hint">
              Pip is hidden until {new Date(p.hidden_until * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}.{" "}
              <button type="button" className="link" onClick={props.onShowNow}>
                Show Pip now
              </button>
            </p>
          )}
        </>
      )}
    </div>
  );
}

const OFFER_KEY = "tidyelp.pip.desktopOffer.v1";

/** Asked once: would the user like Pip on the desktop? Nothing changes unless they say yes. */
export function shouldOfferDesktopPip(p: PipWindow | null, store: Pick<Storage, "getItem"> = localStorage): boolean {
  return !!p && !p.enabled && store.getItem(OFFER_KEY) === null;
}

export function DesktopPipOffer(props: { onAnswer: (yes: boolean) => void }) {
  const answer = (yes: boolean) => {
    localStorage.setItem(OFFER_KEY, yes ? "yes" : "no");
    props.onAnswer(yes);
  };
  return (
    <div className="card">
      <h2>Pip on your desktop?</h2>
      <p className="hint">
        A small Pip can sit on your desktop and show what Tidyelp is doing. It can't change files, steps aside if it's in your way, and you can hide it any time.
      </p>
      <div className="row">
        <button type="button" className="primary" onClick={() => answer(true)}>
          Yes, show Pip
        </button>
        <button type="button" className="link" onClick={() => answer(false)}>
          No thanks
        </button>
      </div>
    </div>
  );
}
