// The task visualizer's cards and folder portals, drawn over Pip's stage.
// Everything here comes from the visualizer state, which only holds what the
// engine approved and reported.

import { inTrunk, lineup, Vis } from "./visualizer";

const MARK: Record<string, string> = {
  waiting: "",
  returned: "Couldn't move",
  skipped: "Skipped",
  left: "Not done",
  restored: "Put back",
};

export function TaskBoard({ vis }: { vis: Vis }) {
  if (vis.task === null || vis.cards.length === 0) return null;
  const { shown, more } = lineup(vis);
  const holding = inTrunk(vis);
  const portals = Object.entries(vis.portals);
  const placed = vis.cards.filter((c) => c.status === "placed").length;
  return (
    <div className="taskboard" aria-label="What Pip is doing">
      <ul className="lineup" aria-label="Files waiting">
        {shown.map((c) => (
          <li key={c.item} className={`filecard ${c.status}`} title={c.reason ?? c.name}>
            <span className="name">{c.name}</span>
            {MARK[c.status] && <span className="mark">{MARK[c.status]}</span>}
            {c.reason && <span className="reason">{c.reason}</span>}
          </li>
        ))}
        {more > 0 && <li className="more">+{more} more</li>}
      </ul>
      <p className="carrying" aria-live="polite">
        {holding
          ? `Moving ${holding.card.name}${holding.others ? ` and ${holding.others} more` : ""}`
          : vis.undo
            ? vis.undo.failed
              ? `Put back ${vis.undo.restored}; ${vis.undo.failed} couldn't be put back`
              : `Put back ${vis.undo.restored}`
            : placed
              ? `${placed} of ${vis.cards.length} done`
              : ""}
      </p>
      <ul className="portals" aria-label="Folders">
        {portals.map(([name, n]) => (
          <li key={name} className={`portal${name === "Trash" ? " trash" : ""}`}>
            <span className="name">{name}</span>
            <span className="count">✓ {n}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
