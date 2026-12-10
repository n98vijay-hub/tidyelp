import { FormEvent, useState } from "react";
import { PlanView } from "./api";
import { byFolder, runLabel, toggleStep } from "./plan";

/** Ask for a plan: an optional goal in the user's words, and whether to use the local AI. */
export function PlanAsk(props: { localAi: boolean; busy: boolean; onAsk: (goal: string, useAi: boolean) => void }) {
  const [goal, setGoal] = useState("");
  function submit(e: FormEvent) {
    e.preventDefault();
    props.onAsk(goal.trim(), props.localAi);
  }
  return (
    <form className="card plan-ask" onSubmit={submit}>
      <h2>Make a plan</h2>
      <p className="hint">
        {props.localAi
          ? "Tell Pip how you'd like Downloads organized. Pip's AI runs on this computer and only sees file names and types, never what's inside, and never private files. You'll see every step before anything moves."
          : "Pip plans with its own suggestions and your rules. Install Ollama to describe a plan in your own words. You'll see every step before anything moves."}
      </p>
      {props.localAi && (
        <>
          <label htmlFor="goal" className="sr">
            How should Pip organize Downloads?
          </label>
          <input id="goal" value={goal} onChange={(e) => setGoal(e.target.value)} placeholder="e.g. put everything from my Goa trip together" maxLength={300} />
        </>
      )}
      <button type="submit" className="primary" disabled={props.busy}>
        Show me a plan
      </button>
    </form>
  );
}

export function PlanPanel(props: {
  view: PlanView;
  chosen: Set<number>;
  setChosen: (s: Set<number>) => void;
  onRun: () => void;
  onCancel: () => void;
  busy: boolean;
}) {
  const { plan, note } = props.view;
  const n = plan.steps.filter((s) => props.chosen.has(s.item_id)).length;
  return (
    <div className="card plan">
      <h2>Pip's plan</h2>
      <p className="hint">
        {/[.!?]$/.test(plan.summary) ? plan.summary : `${plan.summary}.`} {plan.source === "local_ai" ? "Made by Pip's AI on this computer." : "Made from Pip's suggestions and your rules."}
      </p>
      {note && <p className="hint">{note}</p>}
      {plan.steps.length === 0 && <p className="hint">Nothing to do: there are no files to file.</p>}
      {byFolder(plan.steps).map(([folder, steps]) => (
        <fieldset key={folder} className="group">
          <legend>Into Documents/{folder}</legend>
          {steps.map((s) => (
            <label key={s.item_id} className="pick">
              <input type="checkbox" checked={props.chosen.has(s.item_id)} onChange={() => props.setChosen(toggleStep(props.chosen, s.item_id))} />
              <span>
                {s.file_name} <small>{s.why}</small>
              </span>
            </label>
          ))}
        </fieldset>
      ))}
      {plan.dropped.length > 0 && (
        <details className="dropped">
          <summary>
            Pip left out {plan.dropped.length} step{plan.dropped.length === 1 ? "" : "s"} it couldn't allow
          </summary>
          <ul>
            {plan.dropped.map((d, i) => (
              <li key={i}>{d}</li>
            ))}
          </ul>
        </details>
      )}
      <p className="hint">Private files aren't part of plans; Pip files those in your private folder when you approve them.</p>
      <div className="actions">
        <button type="button" className="primary" disabled={props.busy || n === 0} onClick={props.onRun}>
          {runLabel(n)}
        </button>
        <button type="button" className="link" onClick={props.onCancel}>
          Cancel
        </button>
      </div>
    </div>
  );
}
