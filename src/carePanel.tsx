import { useState } from "react";
import { CareReport, openStartupSettings } from "./api";
import { crashText, forecastWait, growingText, startupSummary } from "./care";

/** Read-only look ahead. Every line comes from a measurement on this computer. */
export function CarePanel(props: { report: CareReport | null; onRefresh: () => void }) {
  const [note, setNote] = useState<string | null>(null);
  const r = props.report;
  if (!r) return null;
  const wait = forecastWait(r);
  const openSettings = () =>
    openStartupSettings()
      .then(() => setNote(null))
      .catch((e) => setNote(String(e)));
  return (
    <div className="card">
      <h2>Looking ahead</h2>

      <h3>Storage</h3>
      <p>{r.forecast ? r.forecast.text : wait}</p>

      <h3>Apps using more and more memory</h3>
      {r.growing.length === 0 ? (
        <p className="hint">None right now. Pip checks every 10 minutes while it runs, and needs an hour of checks first.</p>
      ) : (
        <ul>
          {r.growing.map((g) => (
            <li key={g.name}>{growingText(g)}</li>
          ))}
        </ul>
      )}

      <h3>Starts at login</h3>
      <p>{startupSummary(r.startup)}</p>
      {r.startup.length > 0 && (
        <details>
          <summary>Show the list</summary>
          <ul>
            {r.startup.map((i) => (
              <li key={`${i.source}:${i.name}`}>
                {i.name} <span className="hint">({i.source}{i.enabled ? "" : ", turned off"})</span>
              </li>
            ))}
          </ul>
        </details>
      )}
      <div className="actions">
        {r.startup_settings ? (
          <button onClick={openSettings}>Change these in system settings</button>
        ) : (
          <span className="hint">To change these, open your desktop's startup applications settings.</span>
        )}
      </div>
      <p className="hint">Pip only lists these. It never turns them on or off for you.</p>
      {note && <p className="hint">{note}</p>}

      {r.crashes_supported && (
        <>
          <h3>Crashes this week</h3>
          {r.crashes.length === 0 ? (
            <p className="hint">No apps closed unexpectedly in the last 7 days.</p>
          ) : (
            <ul>
              {r.crashes.slice(0, 8).map((c) => (
                <li key={c.app}>{crashText(c)}</li>
              ))}
            </ul>
          )}
        </>
      )}

      <div className="actions">
        <button onClick={props.onRefresh}>Check again</button>
      </div>
    </div>
  );
}
