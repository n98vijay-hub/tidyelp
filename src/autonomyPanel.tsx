import type { Autonomy, Level, Offer } from "./api";
import { minutesUntilTomorrow, TIER_WORDS } from "./activity";

const LEVELS: { id: Level; name: string; words: string }[] = [
  { id: "hands_on", name: "Hands-on", words: "Pip asks before everything. It still watches and tells you what it finds." },
  { id: "helper", name: "Helper", words: "Pip does only the jobs you switched on, and asks about the rest." },
  { id: "autopilot", name: "Autopilot", words: "Like Helper, and Pip offers to take on jobs sooner once you trust it." },
];

/** How much Pip does on its own, and the pause button. */
export function AutonomyPanel(props: {
  autonomy: Autonomy;
  offers: Offer[];
  onAnswer: (o: Offer, yes: boolean) => void;
  onLevel: (l: Level) => void;
  onPause: (minutes: number, resume?: boolean) => void;
  busy: boolean;
}) {
  const { autonomy } = props;
  const p = autonomy.pause;
  return (
    <div className="card">
      <h2>How much Pip does on its own</h2>
      {props.offers.length > 0 && (
        <ul className="list" aria-label="Pip asks">
          {props.offers.map((o) => (
            <li key={`${o.rule_id}-${o.kind}`} className="offer">
              <div>
                <strong>{o.words}</strong>
              </div>
              <div className="actions">
                <button type="button" disabled={props.busy} onClick={() => props.onAnswer(o, true)}>
                  {o.kind === "try_out" ? "Try for a week" : "Yes, do it on your own"}
                </button>
                <button type="button" className="link" disabled={props.busy} onClick={() => props.onAnswer(o, false)}>
                  Not now
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}
      <div role="radiogroup" aria-label="Autonomy level">
        {LEVELS.map((l) => (
          <label key={l.id} className="row level">
            <input type="radio" name="level" checked={autonomy.level === l.id} disabled={props.busy} onChange={() => props.onLevel(l.id)} />
            <span className="grow">
              <strong>{l.name}</strong> {l.words}
            </span>
          </label>
        ))}
      </div>
      {p.state === "running" ? (
        <div className="row filters" role="group" aria-label="Pause Pip">
          <span>Pause Pip:</span>
          <button type="button" disabled={props.busy} onClick={() => props.onPause(60)}>
            1 hour
          </button>
          <button type="button" disabled={props.busy} onClick={() => props.onPause(minutesUntilTomorrow())}>
            Until tomorrow
          </button>
          <button type="button" disabled={props.busy} onClick={() => props.onPause(0)}>
            Until I turn it back on
          </button>
        </div>
      ) : (
        <div className="row">
          <span className="grow">
            Pip is paused{p.state === "until" ? ` until ${new Date(p.at * 1000).toLocaleString()}` : ""}. It won't change anything on its own.
          </span>
          <button type="button" disabled={props.busy} onClick={() => props.onPause(0, true)}>
            Carry on
          </button>
        </div>
      )}
      <p className="hint">
        {autonomy.left_today} of {autonomy.daily_limit} automatic changes left in the last 24 hours.
      </p>
      <details>
        <summary>What Pip may ever do alone</summary>
        <ul className="list">
          {autonomy.jobs.map((j) => (
            <li key={j.job}>
              <div>
                <strong>{j.describe}</strong>
                <span>{TIER_WORDS[j.ceiling]}</span>
              </div>
            </li>
          ))}
        </ul>
      </details>
    </div>
  );
}
