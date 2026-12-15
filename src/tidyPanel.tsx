import type { TidyView } from "./api";

/** Today's tidy: one list Pip prepared, approved with one tap. */
export function TidyPanel(props: {
  view: TidyView;
  onApprove: () => void;
  onReview: () => void;
  onCheck: () => void;
  onInstallers: (yes: boolean) => void;
  busy: boolean;
}) {
  const { view } = props;
  return (
    <div className="card">
      <h2>Today's tidy</h2>
      {view.space_note && <p className="hint">{view.space_note}</p>}
      {view.bundle && view.words ? (
        <>
          <p>
            Pip found <strong>{view.words}</strong>. Everything goes to the Trash, so you can get it back. Large files are never in this list.
          </p>
          <div className="row">
            <button type="button" className="primary" disabled={props.busy} onClick={props.onApprove}>
              Approve today's tidy
            </button>
            <button type="button" className="link" disabled={props.busy} onClick={props.onReview}>
              Look through it first
            </button>
          </div>
        </>
      ) : (
        <div className="row">
          <span className="grow hint">Nothing waiting. Pip looks once a day, while you're away from the computer.</span>
          <button type="button" className="link" disabled={props.busy} onClick={props.onCheck}>
            Check now
          </button>
        </div>
      )}
      {view.installer_offer && (
        <ul className="list">
          <li className="offer">
            <div>
              <strong>{view.installer_offer}</strong>
            </div>
            <div className="actions">
              <button type="button" disabled={props.busy} onClick={() => props.onInstallers(true)}>
                Yes, do it on your own
              </button>
              <button type="button" className="link" disabled={props.busy} onClick={() => props.onInstallers(false)}>
                Not now
              </button>
            </div>
          </li>
        </ul>
      )}
      {view.installers_auto && (
        <div className="row">
          <span className="grow hint">Pip moves installers older than 30 days to the Trash on its own.</span>
          <button type="button" className="link" disabled={props.busy} onClick={() => props.onInstallers(false)}>
            Stop
          </button>
        </div>
      )}
    </div>
  );
}
