import { useState } from "react";
import type { Activity } from "./api";
import { ActivityFilter, filterActivity, FILTERS, kindLabel, pipDidToday } from "./activity";

/** Pip's diary: every decision, including what it held back and why. */
export function ActivityPanel(props: {
  list: Activity[];
  onUndo: (a: Activity) => void;
  onUndoToday: () => void;
  busy: boolean;
}) {
  const [filter, setFilter] = useState<ActivityFilter>("all");
  const shown = filterActivity(props.list, filter).slice(0, 40);
  return (
    <div className="card">
      <h2>Pip's diary</h2>
      <p className="hint">Everything Pip did, what you asked for, and what it left alone and why. Kept on this computer for 90 days.</p>
      <div className="row filters" role="group" aria-label="Show">
        {FILTERS.map((f) => (
          <button key={f.id} type="button" aria-pressed={filter === f.id} onClick={() => setFilter(f.id)}>
            {f.label}
          </button>
        ))}
      </div>
      {shown.length === 0 ? (
        <p className="hint">Nothing here yet.</p>
      ) : (
        <ul className="list history">
          {shown.map((a) => (
            <li key={a.id}>
              <div>
                <strong>{a.summary}</strong>
                <span>
                  {new Date(a.at * 1000).toLocaleString()} · {kindLabel(a)}
                  {a.actor === "pip" && a.kind === "did" ? " · on its own" : ""}
                </span>
              </div>
              {a.undoable && a.batch !== null && (
                <button type="button" disabled={props.busy} onClick={() => props.onUndo(a)}>
                  Undo
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {pipDidToday(props.list) && (
        <button type="button" className="primary" disabled={props.busy} onClick={props.onUndoToday}>
          Undo everything Pip did on its own today
        </button>
      )}
    </div>
  );
}
