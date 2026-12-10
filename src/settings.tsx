import { DigestSettings, DiskDay } from "./api";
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
