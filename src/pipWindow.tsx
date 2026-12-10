// The desktop Pip window (opt-in). It only shows what the engine reports and
// offers two buttons: open Tidyelp, hide for an hour. Its capability allows no
// file commands, so nothing here can change files.

import { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getPipWindow, onPipWindowChanged, pipHideForHour, pipMoveAside, pipOpenMain, PipWindow } from "./api";
import { PipStage } from "./pip/Pip";
import { calmer, direct, initialDirector, loadPipSettings, tick } from "./pip/director";
import { onTaskMessage } from "./pip/taskEvents";
import { bubbleFor } from "./pip/bubble";
import { useSavingPower } from "./pip/power";
import "./pipWindow.css";

const BUBBLE_MS = 6000;
const DRAG_PX = 4;
/** If the cursor rests on Pip this long without clicking, Pip steps aside. */
const LINGER_MS = 2000;

export default function PipWindowApp() {
  const [director, setDirector] = useState(initialDirector);
  const [bubble, setBubble] = useState<string | null>(null);
  const [opts, setOpts] = useState<PipWindow | null>(null);
  const settings = loadPipSettings();
  const saving = useSavingPower(settings.graphics);
  const quiet = useRef(false);
  quiet.current = !!opts?.quiet;

  useEffect(() => {
    let gone = false;
    const stops: (() => void)[] = [];
    getPipWindow().then(setOpts).catch(() => {});
    onPipWindowChanged(setOpts).then((f) => (gone ? f() : stops.push(f)));
    onTaskMessage((m) => {
      setDirector((d) => direct(d, m, loadPipSettings(), Date.now()));
      const text = bubbleFor(m);
      if (text && !quiet.current) setBubble(text);
    }).then((f) => (gone ? f() : stops.push(f)));
    return () => {
      gone = true;
      stops.forEach((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!bubble) return;
    const t = window.setTimeout(() => setBubble(null), BUBBLE_MS);
    return () => window.clearTimeout(t);
  }, [bubble]);

  useEffect(() => {
    if (director.until === null) return;
    const t = window.setTimeout(() => setDirector((d) => tick(d, Date.now())), Math.max(0, director.until - Date.now()) + 20);
    return () => window.clearTimeout(t);
  }, [director.until]);

  // A cursor resting on Pip (not clicking, not on the hide button) means Pip
  // is in the way: it steps to the other side of the screen.
  const linger = useRef<number | undefined>(undefined);
  const stopLinger = () => window.clearTimeout(linger.current);
  const startLinger = () => {
    stopLinger();
    linger.current = window.setTimeout(() => pipMoveAside().catch(() => {}), LINGER_MS);
  };
  useEffect(() => stopLinger, []);

  // Press and move to drag Pip; press and release to open Tidyelp.
  const down = useRef<{ x: number; y: number } | null>(null);
  const onPointerDown = (e: React.PointerEvent) => {
    stopLinger();
    if (e.button === 0) down.current = { x: e.screenX, y: e.screenY };
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const d = down.current;
    if (d && Math.hypot(e.screenX - d.x, e.screenY - d.y) > DRAG_PX) {
      down.current = null;
      getCurrentWindow().startDragging().catch(() => {});
    }
  };
  const onPointerUp = () => {
    if (down.current) pipOpenMain();
    down.current = null;
  };

  // Quiet mode: Pip only breathes.
  const pose = opts?.quiet ? "idle" : calmer(director.pose, settings);
  return (
    <main
      className="pipwin"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerEnter={startLinger}
      onPointerLeave={stopLinger}
      onKeyDown={(e) => {
        if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) {
          e.preventDefault();
          pipOpenMain();
        }
      }}
      role="button"
      tabIndex={0}
      aria-label="Pip. Press Enter to open Tidyelp."
      title="Click to open Tidyelp, drag to move"
    >
      {bubble && (
        <p className="pipwin-bubble" aria-live="polite">
          {bubble}
        </p>
      )}
      <div className="pipwin-stage" aria-hidden="true">
        <PipStage mood={pose} quality="low" lowPower={saving} reducedMotion={settings.reducedMotion || !!opts?.quiet || saving} />
      </div>
      <button
        className="pipwin-hide"
        aria-label="Hide Pip for 1 hour"
        title="Hide Pip for 1 hour"
        onPointerEnter={stopLinger}
        onPointerLeave={startLinger}
        onPointerDown={(e) => e.stopPropagation()}
        onPointerUp={(e) => e.stopPropagation()}
        onClick={() => pipHideForHour()}
      >
        ×
      </button>
    </main>
  );
}
