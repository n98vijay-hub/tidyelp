import { FormEvent, useState } from "react";
import { Entry, fileName, gb, Memory, SpaceView } from "./api";
import { Choice, keepCopy, selectedBytes, selectSuggested, toggle } from "./cleanup";

// ---------- Free up space ----------

export function SpacePanel(props: {
  view: SpaceView;
  choice: Choice;
  setChoice: (c: Choice) => void;
  onTrash: () => void;
  busy: boolean;
}) {
  const { view, choice, setChoice } = props;
  const bytes = selectedBytes(choice, view);
  const nothing = view.duplicates.length + view.old_installers.length + view.large_files.length === 0;
  const tick = (id: number, label: string, size: number) => (
    <label className="pick">
      <input type="checkbox" checked={choice.trash.has(id)} onChange={() => setChoice(toggle(choice, id))} />
      <span>
        {label} <small>{gb(size)}</small>
      </span>
    </label>
  );
  return (
    <div className="card">
      <h2>Free up space</h2>
      {nothing && <p className="hint">No duplicates, old installers or very large files found.</p>}
      {view.skipped_online_only > 0 && (
        <p className="hint">{view.skipped_online_only} cloud files that aren't downloaded were skipped, so checking didn't download them.</p>
      )}
      {view.duplicates.length > 0 && (
        <>
          <h3>Duplicate copies</h3>
          <p className="hint">Pick the copy to keep. Tick the copies to move to the Trash.</p>
          {view.duplicates.map((g) => (
            <fieldset key={g.group} className="group">
              <legend>
                {fileName(g.copies[0].path)} · {g.copies.length} copies · {gb(g.size)} each
              </legend>
              {g.copies.map((f) => {
                const kept = choice.keep[g.group] === f.id;
                return (
                  <div key={f.id} className="copy">
                    <label className="keep">
                      <input type="radio" name={`keep-${g.group}`} checked={kept} onChange={() => setChoice(keepCopy(choice, g.group, f.id))} />
                      Keep
                    </label>
                    <label className="pick">
                      <input type="checkbox" disabled={kept} checked={choice.trash.has(f.id)} onChange={() => setChoice(toggle(choice, f.id))} />
                      <span title={f.path}>{f.path}</span>
                    </label>
                  </div>
                );
              })}
            </fieldset>
          ))}
        </>
      )}
      {view.old_installers.length > 0 && (
        <>
          <h3>Installers older than 30 days</h3>
          {view.old_installers.map((f) => (
            <div key={f.id}>{tick(f.id, fileName(f.path), f.size)}</div>
          ))}
        </>
      )}
      {view.large_files.length > 0 && (
        <>
          <h3>Biggest files</h3>
          <p className="hint">Only tick these if you're sure you don't need them.</p>
          {view.large_files.slice(0, 10).map((f) => (
            <div key={f.id}>{tick(f.id, fileName(f.path), f.size)}</div>
          ))}
        </>
      )}
      {!nothing && (
        <div className="row">
          <button type="button" className="link" onClick={() => setChoice(selectSuggested(choice, view))}>
            Tick extra copies and old installers
          </button>
          <button type="button" className="primary" disabled={props.busy || choice.trash.size === 0} onClick={props.onTrash}>
            Move {choice.trash.size} {choice.trash.size === 1 ? "file" : "files"} ({gb(bytes)}) to the Trash
          </button>
        </div>
      )}
      <p className="hint">Files go to the Trash, so you can get them back. The space comes back when you empty the Trash.</p>
    </div>
  );
}

// ---------- History ----------

function describe(e: Entry): string {
  const name = fileName(e.src);
  if (e.op === "trash") return `Moved ${name} to the Trash`;
  const where = e.dst ? folderOf(e.dst) : "a folder";
  if (e.detail === "Put back (undo)") return `Put ${name} back in ${fileName(folderOf(e.dst ?? ""))}`;
  return `Filed ${name} in ${where}`;
}

function folderOf(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts.length > 1 ? parts.slice(-3, -1).join("/") : path;
}

const STATUS: Record<Entry["status"], string> = { done: "Done", failed: "Didn't happen", undone: "Undone", pending: "Interrupted" };

export function HistoryPanel(props: { entries: Entry[]; onUndo: (e: Entry) => void; busy: boolean }) {
  return (
    <div className="card">
      <h2>Every file change</h2>
      {props.entries.length === 0 ? (
        <p className="hint">Nothing yet. Every file Pip moves or sends to the Trash shows up here, and stays here after you close the app.</p>
      ) : (
        <ul className="list history">
          {props.entries.slice(0, 20).map((e) => (
            <li key={e.id}>
              <div>
                <strong>{describe(e)}</strong>
                <span>
                  {new Date(e.created_at * 1000).toLocaleString()} · {STATUS[e.status]}
                  {e.status === "failed" && e.detail ? `: ${e.detail}` : ""}
                </span>
              </div>
              {e.status === "done" && e.detail !== "Put back (undo)" && (
                <button type="button" disabled={props.busy} onClick={() => props.onUndo(e)}>
                  Undo
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

// ---------- What Pip knows ----------

export function MemoryPanel(props: {
  memory: Memory;
  onName: (name: string | null) => void;
  onAdd: (text: string) => void;
  onEdit: (id: number, text: string) => void;
  onDelete: (id: number) => void;
  onReset: () => void;
}) {
  const { memory } = props;
  const [name, setName] = useState(memory.name ?? "");
  const [fact, setFact] = useState("");
  const [editing, setEditing] = useState<{ id: number; text: string } | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);

  function saveName(e: FormEvent) {
    e.preventDefault();
    props.onName(name.trim() || null);
  }
  function addFact(e: FormEvent) {
    e.preventDefault();
    if (fact.trim()) props.onAdd(fact.trim());
    setFact("");
  }

  return (
    <div className="card">
      <h2>What Pip knows about you</h2>
      <p className="hint">
        Stored only on this computer{memory.stored_in ? ` (${memory.stored_in})` : ""}. Pip never keeps numbers, emails, passwords or what's inside your files.
      </p>
      <form className="row" onSubmit={saveName}>
        <label htmlFor="pip-name">Call me</label>
        <input id="pip-name" value={name} maxLength={40} onChange={(e) => setName(e.target.value)} placeholder="Your name" />
        <button type="submit">Save</button>
      </form>
      <ul className="list">
        {memory.facts.map((f) => (
          <li key={f.id}>
            {editing?.id === f.id ? (
              <form
                className="row grow"
                onSubmit={(e) => {
                  e.preventDefault();
                  props.onEdit(f.id, editing.text);
                  setEditing(null);
                }}
              >
                <label htmlFor={`fact-${f.id}`} className="sr">
                  Edit
                </label>
                <input id={`fact-${f.id}`} value={editing.text} maxLength={120} onChange={(e) => setEditing({ id: f.id, text: e.target.value })} />
                <button type="submit">Save</button>
              </form>
            ) : (
              <>
                <div>
                  <strong>{f.text}</strong>
                </div>
                <span className="actions">
                  <button type="button" className="link" onClick={() => setEditing({ id: f.id, text: f.text })}>
                    Edit
                  </button>
                  <button type="button" className="link" onClick={() => props.onDelete(f.id)}>
                    Delete
                  </button>
                </span>
              </>
            )}
          </li>
        ))}
      </ul>
      <form className="row" onSubmit={addFact}>
        <label htmlFor="pip-fact" className="sr">
          Tell Pip something to remember
        </label>
        <input id="pip-fact" value={fact} maxLength={120} onChange={(e) => setFact(e.target.value)} placeholder="e.g. Prefers fewer pop-ups" />
        <button type="submit">Add</button>
      </form>
      {confirmReset ? (
        <div className="row">
          <span>Forget your name and everything above?</span>
          <button
            type="button"
            className="primary"
            onClick={() => {
              props.onReset();
              setName("");
              setConfirmReset(false);
            }}
          >
            Yes, forget it all
          </button>
          <button type="button" className="link" onClick={() => setConfirmReset(false)}>
            Cancel
          </button>
        </div>
      ) : (
        <button type="button" className="link" onClick={() => setConfirmReset(true)}>
          Forget everything
        </button>
      )}
    </div>
  );
}
