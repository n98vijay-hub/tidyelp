// Pip's desk: an inbox of the approved files on Pip's right (screen left)
// and a shelf of real destination folders on the other side. Everything here
// replays results the engine has already confirmed (see visualizer.ts):
// a paper leaves the inbox only when its move was reported, a folder opens
// for it, and a folder is shown being made only when the engine made it.

import { Html } from "@react-three/drei";
import { useFrame } from "@react-three/fiber";
import { useMemo, useRef } from "react";
import * as THREE from "three";
import { critical, step, step3, Spring, Spring3 } from "./springs";
import { destination, lineup, phase, shelf, ShelfFolder, Vis } from "./visualizer";

type V3 = [number, number, number];

/** Where things sit, in the scene: about where the trunk tip reaches. */
export const INBOX: V3 = [-1.12, 0, 0.92];
const INBOX_TOP = 0.8;
/** Two tiers: a low front row and a raised back row, so every folder and its
 *  label stays in view beside Pip. */
type Slot = { at: V3; stand: number; labelUp: boolean };
const SHELF: Slot[] = [
  { at: [0.95, 0, 0.95], stand: 0.48, labelUp: false },
  { at: [1.58, 0, 0.95], stand: 0.48, labelUp: false },
  { at: [1.15, 0, 0.3], stand: 0.98, labelUp: true },
  { at: [1.72, 0, 0.3], stand: 0.98, labelUp: true },
];
/** Carry phases (match gestures.ts): grip, release. */
const GRIP = 0.33;
const RELEASE = 0.86;

const COLORS = ["#f2b84b", "#7cc6a4", "#8fb4ff", "#f28b82", "#c3a6f5", "#f5a76c"];
function colorFor(name: string) {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return COLORS[h % COLORS.length];
}

const lerp3 = (a: V3, b: V3, k: number): V3 => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
const ease = (x: number) => x * x * (3 - 2 * x);

export function Desk({ vis, now, tip, reducedMotion }: { vis: Vis; now: () => Vis; tip: React.MutableRefObject<THREE.Vector3>; reducedMotion: boolean }) {
  const folders = shelf(vis);
  const waiting = lineup(vis);
  const stack = Math.min(6, waiting.shown.length + (waiting.more > 0 ? 1 : 0));
  return (
    <group>
      <Inbox count={stack} />
      {folders.map((f, i) => (
        <Folder key={f.name} folder={f} slot={SHELF[i]} now={now} reducedMotion={reducedMotion} />
      ))}
      <CarriedPaper now={now} tip={tip} folders={folders} reducedMotion={reducedMotion} />
    </group>
  );
}

function Inbox({ count }: { count: number }) {
  const paper = useMemo(() => new THREE.MeshStandardMaterial({ color: "#ffffff", roughness: 0.7 }), []);
  return (
    <group position={INBOX}>
      {/* stand and tray */}
      <mesh position={[0, 0.36, 0]} castShadow>
        <cylinderGeometry args={[0.05, 0.08, 0.72, 16]} />
        <meshStandardMaterial color="#c9a27a" roughness={0.6} />
      </mesh>
      <mesh position={[0, INBOX_TOP - 0.05, 0]} castShadow>
        <boxGeometry args={[0.5, 0.05, 0.38]} />
        <meshStandardMaterial color="#d9b48c" roughness={0.6} />
      </mesh>
      {Array.from({ length: count }, (_, i) => (
        <mesh key={i} material={paper} position={[Math.sin(i * 2.1) * 0.02, INBOX_TOP - 0.02 + i * 0.012, Math.cos(i * 1.7) * 0.02]} rotation={[0, Math.sin(i * 3.3) * 0.15, 0]} castShadow>
          <boxGeometry args={[0.3, 0.008, 0.22]} />
        </mesh>
      ))}
    </group>
  );
}

function Folder({ folder, slot, now, reducedMotion }: { folder: ShelfFolder; slot: Slot; now: () => Vis; reducedMotion: boolean }) {
  const root = useRef<THREE.Group>(null);
  const flap = useRef<THREE.Group>(null);
  // A folder the engine made pops in with a bounce; others slide in calmly.
  const size = useRef<Spring>({ x: folder.made ? 0 : 0.6, v: 0 });
  const open = useRef<Spring>({ x: 0, v: 0 });
  const color = colorFor(folder.name);
  useFrame((_, delta) => {
    const v = now();
    const p = v.playing;
    const headingHere = !!p && p.steps.some((s) => destination(s.outcome) === folder.name);
    const ph = phase(v, Date.now());
    const wantOpen = headingHere && (p!.motion === "stream" || p!.motion === "fade" || ph > 0.6) ? 1.05 : 0;
    open.current = step(open.current, wantOpen, 140, reducedMotion ? critical(140) : 9, delta);
    size.current = step(size.current, 1, 120, folder.made && !reducedMotion ? 7 : critical(120), delta);
    if (flap.current) flap.current.rotation.x = open.current.x;
    if (root.current) {
      const s = Math.max(0.001, size.current.x);
      root.current.scale.set(s, s, s);
    }
  });
  return (
    <group position={slot.at} rotation={[0, -0.35, 0]}>
      <group ref={root}>
        {/* stand */}
        <mesh position={[0, slot.stand / 2, 0]} castShadow>
          <boxGeometry args={[0.36, slot.stand, 0.22]} />
          <meshStandardMaterial color="#e7cfae" roughness={0.7} />
        </mesh>
        <group position={[0, slot.stand, 0]}>
          {/* back with tab */}
          <mesh position={[0, 0.17, -0.03]} castShadow>
            <boxGeometry args={[0.42, 0.34, 0.02]} />
            <meshStandardMaterial color={color} roughness={0.55} />
          </mesh>
          <mesh position={[-0.11, 0.36, -0.03]}>
            <boxGeometry args={[0.16, 0.05, 0.02]} />
            <meshStandardMaterial color={color} roughness={0.55} />
          </mesh>
          {/* papers inside, one per file placed (up to 5) */}
          {Array.from({ length: Math.min(5, folder.count) }, (_, i) => (
            <mesh key={i} position={[0, 0.14 + i * 0.008, -0.005 + i * 0.004]}>
              <boxGeometry args={[0.36, 0.28, 0.004]} />
              <meshStandardMaterial color="#ffffff" />
            </mesh>
          ))}
          {/* front flap, hinged at the bottom */}
          <group ref={flap} position={[0, 0, 0.02]}>
            <mesh position={[0, 0.14, 0]} castShadow>
              <boxGeometry args={[0.42, 0.28, 0.02]} />
              <meshStandardMaterial color={color} roughness={0.5} />
            </mesh>
          </group>
        </group>
      </group>
      <Html position={slot.labelUp ? [0, slot.stand + 0.5, 0] : [0, 0.12, 0.2]} center style={{ pointerEvents: "none" }}>
        <div className="folder-label">
          {folder.name}
          {folder.count > 0 && <span> · {folder.count}</span>}
        </div>
      </Html>
    </group>
  );
}

/** The paper Pip is moving: lifted from the inbox by the trunk, swinging on
 *  a spring as it's carried, then dropped into its folder. Streams of quick
 *  moves fly straight across in a little arc. */
function CarriedPaper({ now, tip, folders, reducedMotion }: { now: () => Vis; tip: React.MutableRefObject<THREE.Vector3>; folders: ShelfFolder[]; reducedMotion: boolean }) {
  const mesh = useRef<THREE.Group>(null);
  const body = useRef<Spring3>({ x: [INBOX[0], INBOX_TOP, INBOX[2]], v: [0, 0, 0] });
  const released = useRef<V3 | null>(null);
  const slot = (name: string | undefined): V3 => {
    const i = Math.max(0, folders.findIndex((f) => f.name === name));
    const { at, stand } = SHELF[Math.min(i, SHELF.length - 1)];
    return [at[0], stand + 0.2, at[2]];
  };
  useFrame((_, delta) => {
    const m = mesh.current;
    if (!m) return;
    const v = now();
    const p = v.playing;
    if (!p || p.motion === "fade" || p.motion === "return" || reducedMotion) {
      m.visible = false;
      released.current = null;
      body.current = { x: [INBOX[0], INBOX_TOP, INBOX[2]], v: [0, 0, 0] };
      return;
    }
    m.visible = true;
    const ph = phase(v, Date.now());
    const dest = slot(destination(p.steps[0].outcome));
    const start: V3 = [INBOX[0], INBOX_TOP + 0.02, INBOX[2]];
    if (p.motion === "stream") {
      // Quick move: an arc from the inbox into the folder.
      const k = ease(ph);
      const pos = lerp3(start, dest, k);
      pos[1] += Math.sin(Math.PI * k) * 0.5;
      m.position.set(...pos);
      m.rotation.set(-0.3 + k * 0.3, k * 2, 0);
      const s = 1 - Math.max(0, k - 0.8) * 4;
      m.scale.setScalar(Math.max(0.05, s));
      return;
    }
    m.scale.setScalar(1);
    if (ph < GRIP) {
      // Lying in the inbox until the trunk grips it.
      body.current = { x: start, v: [0, 0, 0] };
      m.position.set(...start);
      m.rotation.set(-Math.PI / 2, 0, 0.1);
      released.current = null;
    } else if (ph < RELEASE) {
      // Held by the trunk tip: it follows on a spring, so it swings and lags.
      const target: V3 = [tip.current.x, tip.current.y - 0.14, tip.current.z + 0.02];
      body.current = step3(body.current, target, 220, 13, delta);
      const [x, y, z] = body.current.x;
      m.position.set(x, y, z);
      const [vx, , vz] = body.current.v;
      m.rotation.set(-0.15 + vz * 0.08, 0, -vx * 0.12);
    } else {
      // Let go: it drops into the folder.
      if (!released.current) released.current = [...body.current.x] as V3;
      const k = ease(Math.min(1, (ph - RELEASE) / (1 - RELEASE)));
      const pos = lerp3(released.current, [dest[0], dest[1] - 0.12, dest[2]], k);
      m.position.set(...pos);
      m.rotation.set(-0.05, -0.45, 0);
      m.scale.setScalar(1 - k * 0.35);
    }
  });
  return (
    <group ref={mesh} visible={false}>
      <mesh castShadow>
        <boxGeometry args={[0.24, 0.3, 0.008]} />
        <meshStandardMaterial color="#ffffff" roughness={0.6} />
      </mesh>
      <mesh position={[0, 0.09, 0.006]}>
        <boxGeometry args={[0.16, 0.035, 0.003]} />
        <meshStandardMaterial color="#0f7b6c" />
      </mesh>
      {[0.03, -0.02, -0.07].map((y) => (
        <mesh key={y} position={[0, y, 0.006]}>
          <boxGeometry args={[0.16, 0.016, 0.003]} />
          <meshStandardMaterial color="#c9c9d6" />
        </mesh>
      ))}
    </group>
  );
}
