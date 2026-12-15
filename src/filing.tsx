import { FormEvent, useState } from "react";
import { AutopilotFiled, AutopilotStatus, OrganizeItem, Proposal, Rule, RuleKind } from "./api";
import { proposalText, ruleLabel } from "./insights";

/** "Documents/Finance/Taxes" -> ["Documents", "Finance/Taxes"] */
function splitDestination(d: string): [string, string] {
  const i = d.indexOf("/");
  return i < 0 ? [d, ""] : [d.slice(0, i), d.slice(i + 1)];
}

function DownloadRow(props: {
  item: OrganizeItem;
  onApprove: (s: OrganizeItem, folder?: string) => void;
  onTrash: (s: OrganizeItem) => void;
  onCheck: (s: OrganizeItem) => void;
  busy: boolean;
}) {
  const { item: s } = props;
  const [root, suggested] = splitDestination(s.destination);
  const [editing, setEditing] = useState(false);
  const [folder, setFolder] = useState(suggested);

  function submit(e: FormEvent) {
    e.preventDefault();
    const f = folder.trim();
    if (f) props.onApprove(s, f === suggested ? undefined : f);
  }

  return (
    <li className="download">
      <div>
        <strong>{s.file_name}</strong>
        <span>
          {s.destination} · {s.reason}
        </span>
        {s.sensitive && <em>Looks private: check where it should go</em>}
        {s.syncs_to && <em className="sync">This folder syncs to {s.syncs_to}</em>}
        {s.signals.map((g) =>
          // A program file is expected for an installer, so it's a note, not a red warning.
          g.kind === "runs_code" ? (
            <span key={g.kind} className="note">{g.text}.</span>
          ) : (
            <em key={g.kind} className="warn">
              Warning sign: {g.text}
            </em>
          ),
        )}
        {s.signals.some((g) => g.kind !== "runs_code") && (
          <span className="note">A warning sign, not a virus detection.</span>
        )}
        <div className="actions">
          <button type="button" className="link" onClick={() => setEditing(!editing)}>
            {editing ? "Keep Pip's folder" : "Change folder"}
          </button>
          {s.category === "Installer" && (
            <button type="button" className="link" disabled={props.busy} onClick={() => props.onTrash(s)}>
              Already installed? Move to Trash
            </button>
          )}
          {s.signals.length > 0 && (
            <button type="button" className="link" disabled={props.busy} onClick={() => props.onCheck(s)}>
              Check with antivirus
            </button>
          )}
        </div>
        {editing && (
          <form className="row" onSubmit={submit}>
            <label htmlFor={`f${s.id}`}>Folder inside {root}</label>
            <input id={`f${s.id}`} value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="Hobbies/3D prints" />
            <button type="submit">File here</button>
          </form>
        )}
      </div>
      {!editing && (
        <button type="button" onClick={() => props.onApprove(s)}>
          Approve
        </button>
      )}
    </li>
  );
}

export function DownloadsPanel(props: {
  items: OrganizeItem[];
  onApprove: (s: OrganizeItem, folder?: string) => void;
  onTrash: (s: OrganizeItem) => void;
  onCheck: (s: OrganizeItem) => void;
  onUndo: () => void;
  proposal: Proposal | null;
  onAccept: (p: Proposal) => void;
  onDecline: (p: Proposal) => void;
  busy: boolean;
}) {
  if (props.items.length === 0 && !props.proposal) return null;
  return (
    <div className="card">
      <h2>Where your files go</h2>
      {props.proposal && (
        <div className="offer">
          <p>{proposalText(props.proposal)}</p>
          <div className="actions">
            <button type="button" onClick={() => props.onAccept(props.proposal!)}>
              Yes, make a rule
            </button>
            <button type="button" className="link" onClick={() => props.onDecline(props.proposal!)}>
              No thanks
            </button>
          </div>
        </div>
      )}
      <ul className="list">
        {props.items.map((s) => (
          <DownloadRow key={s.id} item={s} onApprove={props.onApprove} onTrash={props.onTrash} onCheck={props.onCheck} busy={props.busy} />
        ))}
      </ul>
      <button type="button" className="link" onClick={props.onUndo}>
        Undo last move
      </button>
    </div>
  );
}

export function RulesPanel(props: {
  rules: Rule[];
  onSave: (kind: RuleKind, value: string, folder: string) => Promise<boolean>;
  onDelete: (id: number) => void;
  onAuto: (id: number, auto: boolean) => void;
}) {
  const [kind, setKind] = useState<RuleKind>("extension");
  const [value, setValue] = useState("");
  const [folder, setFolder] = useState("");

  async function add(e: FormEvent) {
    e.preventDefault();
    if (!value.trim() || !folder.trim()) return;
    if (await props.onSave(kind, value, folder)) {
      setValue("");
      setFolder("");
    }
  }

  return (
    <div className="card">
      <h2>Your filing rules</h2>
      <p className="hint">
        Rules decide where Pip suggests filing new downloads. Private documents always go to a private folder first.
        Nothing moves until you approve it, unless you tick "Let Pip do this automatically" on a rule.
      </p>
      {props.rules.length === 0 ? (
        <p className="hint">No rules yet.</p>
      ) : (
        <ul className="list">
          {props.rules.map((r) => (
            <li key={r.id}>
              <div>
                <strong>{ruleLabel(r.kind, r.value)}</strong>
                <span>go to Documents/{r.folder}</span>
                <label className="auto-toggle">
                  <input type="checkbox" checked={r.auto} onChange={(e) => props.onAuto(r.id, e.target.checked)} />
                  Let Pip do this automatically
                </label>
              </div>
              <button type="button" className="link" onClick={() => props.onDelete(r.id)}>
                Delete
              </button>
            </li>
          ))}
        </ul>
      )}
      <form className="rule-form" onSubmit={add}>
        <label className="row">
          When
          <select value={kind} onChange={(e) => setKind(e.target.value as RuleKind)}>
            <option value="extension">the file type is</option>
            <option value="name_contains">the name contains</option>
          </select>
        </label>
        <label className="row">
          <span className="sr">{kind === "extension" ? "File type" : "Part of the name"}</span>
          <input value={value} onChange={(e) => setValue(e.target.value)} placeholder={kind === "extension" ? "stl" : "invoice"} />
        </label>
        <label className="row">
          File in Documents/
          <input value={folder} onChange={(e) => setFolder(e.target.value)} placeholder="Hobbies/3D prints" />
        </label>
        <button type="submit" className="primary">
          Add rule
        </button>
      </form>
    </div>
  );
}

/** Autopilot: what Pip will file on its own soon, what it just filed (with
 *  Undo), the daily allowance and the pause switch. */
export function AutopilotPanel(props: {
  status: AutopilotStatus;
  recent: AutopilotFiled[];
  autoRules: number;
  onPause: (paused: boolean) => void;
  onUndo: (f: AutopilotFiled) => void;
  busy: boolean;
}) {
  const { status, recent } = props;
  if (props.autoRules === 0 && recent.length === 0) return null;
  return (
    <div className="card">
      <h2>Autopilot</h2>
      <p className="hint">
        Pip files new downloads on its own only for rules you set to automatic, a minute after they finish. It never
        moves private files, programs, scripts or anything with a warning sign, and only files into Documents. Every
        move can be undone.
      </p>
      {!status.watching && <p className="hint">Turn on "Watch my Downloads folder" for Autopilot to work.</p>}
      <label className="row">
        <input type="checkbox" checked={status.paused} onChange={(e) => props.onPause(e.target.checked)} />
        Pause Autopilot
      </label>
      <p className="hint">
        {status.left_today} of {status.daily_limit} automatic moves left in the last 24 hours.
      </p>
      {status.waiting.length > 0 && (
        <ul className="list" aria-label="Filing soon">
          {status.waiting.map(([name, secs]) => (
            <li key={name}>
              <div>
                <strong>{name}</strong>
                <span>Pip files this in {secs < 5 ? "a moment" : `${secs} seconds`}</span>
              </div>
            </li>
          ))}
        </ul>
      )}
      {recent.length > 0 && (
        <ul className="list" aria-label="Filed automatically">
          {recent.map((f) => (
            <li key={f.batch}>
              <div>
                <strong>{f.file_name}</strong>
                <span>filed into {f.destination}</span>
              </div>
              <button type="button" className="link" disabled={props.busy} onClick={() => props.onUndo(f)}>
                Undo
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
