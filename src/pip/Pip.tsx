// Pip, the Tidyelp mascot, rendered in real-time 3D.
//
// Two ways Pip can appear:
// 1. A rigged, artist-made model at /models/pip.glb (the HD target). Its
//    animation clips should be named Idle, Work, Happy and Talk.
// 2. Until that model exists, a stylized stand-in built from shapes here,
//    with the same moods, so the rest of the app can be built against it.

import { Canvas, useFrame, useThree } from "@react-three/fiber";
import { ContactShadows, Environment, Lightformer, useAnimations, useGLTF } from "@react-three/drei";
import { Suspense, useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import type { Pose } from "./director";
import { blinkAt, BlinkState, gazeAngles, reachTrunk, scheduleBlink, TRUNK, Vec3 } from "./controllers";
import { findRig, JointName, PipRig, trunkChain } from "./rig";
import type { GestureFrame } from "./gestures";
import { step, Spring } from "./springs";
import { Desk } from "./Desk";
import type { Vis } from "./visualizer";

/** Pip's poses from the behaviour director, plus "talk" while chatting.
 *  "happy" is the older name for "celebrate". */
export type Mood = Pose | "talk" | "happy";
export type Quality = "hd" | "low";

const SKIN = "#9aa9c6";
const MODEL_URL = "/models/pip.glb";

function useHasModel() {
  const [has, setHas] = useState(false);
  useEffect(() => {
    fetch(MODEL_URL, { method: "HEAD" })
      .then((r) => setHas(r.ok && !(r.headers.get("content-type") ?? "").includes("text/html")))
      .catch(() => setHas(false));
  }, []);
  return has;
}

/** Clip names from the artist brief first, then the older names. */
const CLIPS: Record<Mood, string[]> = {
  idle: ["Idle_Breathe", "Idle"],
  observe: ["Alert", "Idle_Breathe", "Idle"],
  think: ["Think", "Idle_Breathe", "Idle"],
  wait_ask: ["Wait_Ask", "Idle_Breathe", "Idle"],
  work: ["Work_Focus", "Work"],
  verify: ["Work_Focus", "Work"],
  celebrate: ["Celebrate", "Happy"],
  happy: ["Celebrate", "Happy"],
  sad: ["Sad_Small", "Idle_Breathe", "Idle"],
  alert: ["Alert", "Idle_Breathe", "Idle"],
  recover: ["Carry", "Work_Focus", "Work"],
  talk: ["Talk", "Idle_Breathe", "Idle"],
};

function ArtistPip({ mood }: { mood: Mood }) {
  const group = useRef<THREE.Group>(null);
  // Draco and Meshopt decoders are off: they download code from a CDN, which the
  // app's security policy blocks. Export pip.glb without that compression.
  const { scene, animations } = useGLTF(MODEL_URL, false, false);
  const { actions } = useAnimations(animations, group);
  useEffect(() => {
    // Tell the artist (in the dev console) which rig joints the controllers can't find.
    const { missing } = findRig(scene);
    if (missing.length) console.warn(`pip.glb is missing rig joints: ${missing.join(", ")}`);
  }, [scene]);
  useEffect(() => {
    const name = CLIPS[mood].find((c) => actions[c]);
    const action = name ? actions[name] : null;
    action?.reset().fadeIn(0.3).play();
    return () => {
      action?.fadeOut(0.3);
    };
  }, [mood, actions]);
  return <primitive ref={group} object={scene} />;
}

/** Where each part of the stand-in heads for a pose. Pip blends toward these
 *  every frame, so poses flow into each other instead of snapping. */
type Target = {
  tiltZ: number; // head-and-body tilt (thinking)
  leanX: number; // lean forward (+) or droop
  turnY: number; // turn toward something
  lift: number; // height above the ground
  ears: number; // ear spread: 0.35 normal, higher = out, lower = droop
  reachZ: number; // where the trunk tip reaches: forward from the trunk's base
  reachY: number; // ...and up (negative = down)
};

/** Where Pip looks for each pose, in the scene (the camera is the user). */
const LOOK: Record<string, Vec3> = {
  user: [0, 1.5, 6.4],
  up: [0.4, 4.5, 3],
  work: [0, 0.6, 2.2],
  side: [2.2, 1.4, 3],
  down: [0, 0.2, 2.5],
  cards: [-2.4, 0.5, 2],
  portals: [2.4, 0.5, 2],
};

/** Reads the gesture to play this frame (see gestures.ts), or null. Read every
 *  frame, so a carry moves smoothly without re-rendering React. */
export type GestureSource = () => GestureFrame | null;

const TARGETS: Record<Mood, Target & { look: keyof typeof LOOK }> = {
  idle: { tiltZ: 0, leanX: 0, turnY: 0, lift: 0, ears: 0.35, reachZ: 0.12, reachY: -0.62, look: "user" },
  talk: { tiltZ: 0, leanX: 0.03, turnY: 0, lift: 0, ears: 0.4, reachZ: 0.2, reachY: -0.56, look: "user" },
  observe: { tiltZ: 0.03, leanX: 0.04, turnY: 0.35, lift: 0, ears: 0.15, reachZ: 0.25, reachY: -0.52, look: "side" },
  think: { tiltZ: 0.14, leanX: 0, turnY: -0.1, lift: 0, ears: 0.3, reachZ: 0.2, reachY: -0.22, look: "up" },
  wait_ask: { tiltZ: 0.05, leanX: 0.07, turnY: 0, lift: 0, ears: 0.45, reachZ: 0.42, reachY: -0.42, look: "user" },
  work: { tiltZ: 0, leanX: 0.08, turnY: 0, lift: 0, ears: 0.35, reachZ: 0.5, reachY: -0.38, look: "work" },
  verify: { tiltZ: 0, leanX: 0.05, turnY: 0.08, lift: 0, ears: 0.3, reachZ: 0.48, reachY: -0.15, look: "work" },
  celebrate: { tiltZ: 0, leanX: -0.04, turnY: 0, lift: 0, ears: 0.6, reachZ: 0.32, reachY: 0.22, look: "user" },
  happy: { tiltZ: 0, leanX: -0.04, turnY: 0, lift: 0, ears: 0.6, reachZ: 0.32, reachY: 0.22, look: "user" },
  sad: { tiltZ: -0.05, leanX: 0.1, turnY: 0, lift: -0.03, ears: 0.05, reachZ: 0.04, reachY: -0.64, look: "down" },
  alert: { tiltZ: 0, leanX: -0.05, turnY: 0.3, lift: 0.04, ears: 0.9, reachZ: 0.3, reachY: -0.5, look: "side" },
  recover: { tiltZ: 0, leanX: 0.06, turnY: -0.25, lift: 0, ears: 0.35, reachZ: 0.48, reachY: -0.3, look: "work" },
};

const FIELDS = ["tiltZ", "leanX", "turnY", "lift", "ears", "reachZ", "reachY"] as const;

/** Code-built stand-in with the artist rig's joint names (see rig.ts), driven
 *  by the same controllers the artist model will use. A prototype, not the final look. */
function ShapePip({
  mood,
  reducedMotion,
  gesture,
  tip,
}: {
  mood: Mood;
  reducedMotion: boolean;
  gesture?: GestureSource;
  /** Receives the trunk tip's position in the scene every frame (for the desk). */
  tip?: React.MutableRefObject<THREE.Vector3>;
}) {
  const root = useRef<THREE.Group>(null);
  const lids = useRef<THREE.Group>(null);
  const mouth = useRef<THREE.Mesh>(null);
  const ears = useRef<Spring>({ x: 0, v: 0 });
  const tailSwing = useRef<Spring>({ x: 0, v: 0 });
  const lastTurn = useRef(0);
  const rig = useRef<PipRig | null>(null);
  const trunkAngles = useRef<number[]>(new Array(TRUNK.lengths.length).fill(0));
  const blink = useRef<BlinkState>(scheduleBlink(1, Math.random));
  const eyePos = useMemo(() => new THREE.Vector3(), []);

  const { skin, pink, white, dark } = useMemo(
    () => ({
      skin: new THREE.MeshPhysicalMaterial({ color: SKIN, roughness: 0.55, clearcoat: 0.25, sheen: 0.4, sheenColor: new THREE.Color("#dfe7f5") }),
      pink: new THREE.MeshPhysicalMaterial({ color: "#f2a9b8", roughness: 0.6 }),
      white: new THREE.MeshPhysicalMaterial({ color: "#ffffff", roughness: 0.15, clearcoat: 1 }),
      dark: new THREE.MeshPhysicalMaterial({ color: "#1e1e30", roughness: 0.1, clearcoat: 1 }),
    }),
    [],
  );

  const pose = useRef<Target>({ ...TARGETS.idle });
  const look = useRef(new THREE.Vector3(...LOOK.user));
  useFrame(({ clock }, delta) => {
    const t = clock.getElapsedTime();
    const r = root.current;
    if (!r) return;
    if (!rig.current) rig.current = findRig(r);
    const j = rig.current.joints;
    const g = gesture?.() ?? null;
    // A gesture (a carry) steers the body and trunk; the pose still sets the face and ears.
    const target = g ? { ...TARGETS[mood], ...g, look: g.look === "user" ? TARGETS[mood].look : g.look } : TARGETS[mood];
    const p = pose.current;
    // Ease toward the pose; about a third of a second to settle, quicker during a gesture.
    const k = 1 - Math.exp(-Math.min(delta, 0.1) * (g ? 12 : 6));
    for (const key of FIELDS) p[key] += (target[key] - p[key]) * k;
    look.current.lerp(new THREE.Vector3(...LOOK[target.look]), k);
    const motion = reducedMotion ? 0.3 : 1;
    const busy = mood === "work" || mood === "recover";
    const joyful = mood === "celebrate" || mood === "happy";

    // Body: breathing and gentle sway underneath every pose.
    const breathe = Math.sin(t * 2) * 0.01 * motion;
    r.scale.set(1 + breathe, 1 - breathe, 1);
    const hop = joyful && !reducedMotion ? Math.abs(Math.sin(t * 5)) * 0.2 : 0;
    const bob = busy ? Math.abs(Math.sin(t * 6)) * 0.05 * motion : 0;
    r.position.y = p.lift + hop + bob;
    r.rotation.z = p.tiltZ + (busy ? Math.sin(t * 6) * 0.03 * motion : 0);
    r.rotation.x = p.leanX;
    r.rotation.y = p.turnY + Math.sin(t * 0.4) * (g ? 0.02 : 0.12) * motion + (joyful && !reducedMotion ? Math.sin(t * 2.5) * 0.25 : 0);

    // How fast Pip is turning drives the physics below: ears and tail lag
    // behind a turn and swing back, feet step, weight shifts.
    const dt = Math.min(Math.max(delta, 1 / 240), 1 / 15);
    const turnSpeed = (p.turnY - lastTurn.current) / dt;
    lastTurn.current = p.turnY;
    ears.current = step(ears.current, -turnSpeed * 0.18 * motion, 90, 7, dt);
    tailSwing.current = step(tailSwing.current, -turnSpeed * 0.4 * motion, 60, 5, dt);
    r.position.x = Math.sin(p.turnY) * 0.07;

    // Small steps while turning: front feet lift in turn, back feet follow.
    const stepping = Math.min(1, Math.abs(turnSpeed) / 1.2) * motion;
    const gait = t * 11;
    if (j.leg_FL_01) j.leg_FL_01.rotation.x = -Math.max(0, Math.sin(gait)) * 0.4 * stepping;
    if (j.leg_FR_01) j.leg_FR_01.rotation.x = -Math.max(0, Math.sin(gait + Math.PI)) * 0.4 * stepping;
    if (j.leg_BL_01) j.leg_BL_01.rotation.x = Math.max(0, Math.sin(gait + Math.PI)) * 0.3 * stepping;
    if (j.leg_BR_01) j.leg_BR_01.rotation.x = Math.max(0, Math.sin(gait)) * 0.3 * stepping;

    // Ears move on their own, slightly out of step, and swing with turns.
    const flapSpeed = joyful ? 7 : busy ? 5 : mood === "alert" ? 3 : 2.2;
    const amp = (mood === "sad" ? 0.05 : 0.2) * motion;
    if (j.ear_L_01) j.ear_L_01.rotation.y = p.ears + Math.sin(t * flapSpeed) * amp + ears.current.x;
    if (j.ear_R_01) j.ear_R_01.rotation.y = -p.ears - Math.sin(t * flapSpeed * 0.93 + 0.6) * amp + ears.current.x;

    // Trunk: reach for the pose's point, with a small living sway on top.
    const sway = (mood === "verify" || mood === "think" ? 0.01 : busy ? 0.05 : 0.025) * motion;
    const goal: [number, number] = [p.reachZ + Math.sin(t * (busy ? 6 : 1.3)) * sway, p.reachY + Math.cos(t * 1.1) * sway];
    trunkAngles.current = reachTrunk(goal, TRUNK, trunkAngles.current, 4);
    // Gripping: the last joints curl under, wrapping the paper.
    const chain = trunkChain(rig.current);
    chain.forEach((joint, i) => {
      const curl = g?.holding && i >= chain.length - 3 ? 0.32 : 0;
      joint.rotation.x = (trunkAngles.current[i] ?? 0) + curl;
      joint.rotation.z = Math.sin(t * 1.1 + i * 0.4) * 0.02 * motion;
    });
    if (tip && j.trunk_tip) {
      r.updateMatrixWorld();
      j.trunk_tip.getWorldPosition(tip.current);
    }

    // Tail swishes gently, more when happy.
    for (let i = 1; i <= 4; i++) {
      const tail = j[`tail_0${i}` as JointName];
      if (tail) tail.rotation.y = Math.sin(t * (joyful ? 6 : 1.6) - i * 0.5) * (joyful ? 0.35 : 0.15) * motion + tailSwing.current.x * (i / 4);
    }

    // Eyes look at the pose's point of interest; lids blink on an irregular rhythm.
    for (const name of ["eye_L", "eye_R"] as const) {
      const eye = j[name];
      if (!eye) continue;
      eye.parent?.getWorldPosition(eyePos);
      const g = gazeAngles([eyePos.x, eyePos.y, eyePos.z], [look.current.x, look.current.y, look.current.z]);
      eye.rotation.y = g.yaw - r.rotation.y;
      eye.rotation.x = -g.pitch;
    }
    const b = blinkAt(blink.current, t, Math.random);
    blink.current = b.state;
    if (lids.current) lids.current.scale.y = 1 - b.closed * 0.9;

    if (mouth.current) {
      const talking = mood === "talk";
      const smile = joyful ? 0.9 : mood === "sad" ? 0.25 : 0.5;
      mouth.current.scale.y = talking ? 0.4 + Math.abs(Math.sin(t * 14)) * 0.8 : smile;
    }
  });

  // Each trunk joint holds a tapered piece and the next joint.
  const trunk = (i: number): React.ReactNode =>
    i >= TRUNK.lengths.length ? (
      <group name="trunk_tip" />
    ) : (
      <group name={`trunk_0${i + 1}`}>
        <mesh material={skin} position={[0, -TRUNK.lengths[i] / 2, 0]} castShadow>
          <sphereGeometry args={[0.15 - i * 0.012, 32, 32]} />
        </mesh>
        <group position={[0, -TRUNK.lengths[i], 0]}>{trunk(i + 1)}</group>
      </group>
    );

  const ear = (side: "L" | "R") => {
    const x = side === "L" ? -1 : 1;
    return (
      <group name={`ear_${side}_01`} position={[0.55 * x, 0.05, -0.05]}>
        <mesh material={skin} position={[0.35 * x, 0, 0]} scale={[0.55, 0.62, 0.08]} castShadow>
          <sphereGeometry args={[0.8, 48, 48]} />
        </mesh>
        <mesh material={pink} position={[0.33 * x, 0, 0.05]} scale={[0.38, 0.45, 0.03]}>
          <sphereGeometry args={[0.8, 48, 48]} />
        </mesh>
      </group>
    );
  };

  return (
    <group ref={root} name="root">
      {/* body */}
      <mesh material={skin} position={[0, 0.75, -0.15]} scale={[1, 0.85, 0.95]} castShadow>
        <sphereGeometry args={[0.75, 64, 64]} />
      </mesh>
      {(
        [
          ["leg_FL_01", -0.4, 0.25],
          ["leg_FR_01", 0.4, 0.25],
          ["leg_BL_01", -0.35, -0.45],
          ["leg_BR_01", 0.35, -0.45],
        ] as const
      ).map(([name, x, z]) => (
        <group key={name} name={name} position={[x, 0.22, z]}>
          <mesh material={skin} castShadow>
            <capsuleGeometry args={[0.18, 0.25, 8, 24]} />
          </mesh>
        </group>
      ))}
      {/* tail */}
      <group name="tail_01" position={[0, 0.8, -0.85]} rotation={[0.9, 0, 0]}>
        <group name="tail_02" position={[0, -0.08, 0]}>
          <group name="tail_03" position={[0, -0.08, 0]}>
            <group name="tail_04" position={[0, -0.08, 0]}>
              <mesh material={dark} position={[0, -0.03, 0]}>
                <sphereGeometry args={[0.035, 12, 12]} />
              </mesh>
            </group>
            <mesh material={skin}>
              <sphereGeometry args={[0.03, 12, 12]} />
            </mesh>
          </group>
          <mesh material={skin}>
            <sphereGeometry args={[0.035, 12, 12]} />
          </mesh>
        </group>
      </group>
      {/* head */}
      <group name="head" position={[0, 1.65, 0.25]}>
        <mesh material={skin} scale={[1, 0.92, 0.9]} castShadow>
          <sphereGeometry args={[0.62, 64, 64]} />
        </mesh>
        {ear("L")}
        {ear("R")}
        {/* eyes: the whites stay, the pupils turn (eye_L / eye_R), lids blink */}
        <group ref={lids}>
          {[-0.22, 0.22].map((x) => (
            <group key={x} position={[x, 0.12, 0.5]}>
              <mesh material={white} scale={[1, 1.2, 0.6]}>
                <sphereGeometry args={[0.12, 32, 32]} />
              </mesh>
              <group name={x < 0 ? "eye_L" : "eye_R"}>
                <mesh material={dark} position={[0, -0.01, 0.06]} scale={[1, 1.25, 0.6]}>
                  <sphereGeometry args={[0.075, 32, 32]} />
                </mesh>
                <mesh material={white} position={[0.025, 0.04, 0.11]}>
                  <sphereGeometry args={[0.02, 16, 16]} />
                </mesh>
              </group>
            </group>
          ))}
        </group>
        {/* cheeks */}
        {[-0.36, 0.36].map((x) => (
          <mesh key={x} position={[x, -0.08, 0.45]} scale={[1, 0.6, 0.3]}>
            <sphereGeometry args={[0.09, 24, 24]} />
            <meshStandardMaterial color="#ff8fa3" transparent opacity={0.55} />
          </mesh>
        ))}
        {/* mouth */}
        <mesh ref={mouth} name="jaw" material={dark} position={[0.2, -0.3, 0.48]} scale={[1.4, 0.5, 0.5]}>
          <sphereGeometry args={[0.06, 24, 24]} />
        </mesh>
        {/* trunk: a chain of 8 joints, bent by the reach solver */}
        <group position={[0, -0.12, 0.5]}>{trunk(0)}</group>
        {/* tusks */}
        {[-0.18, 0.18].map((x) => (
          <mesh key={x} material={white} position={[x, -0.32, 0.42]} rotation={[0.6, 0, x > 0 ? -0.3 : 0.3]}>
            <coneGeometry args={[0.035, 0.16, 16]} />
          </mesh>
        ))}
      </group>
    </group>
  );
}

/** Seconds of idling before Pip slows down to save power. */
export const REST_AFTER_S = 20;
/** Frames per second while resting: enough for breathing and blinking. */
export const REST_FPS = 12;

/** While resting, asks for a new frame a few times a second instead of every screen refresh. */
function RestTicker() {
  const invalidate = useThree((s) => s.invalidate);
  useEffect(() => {
    const t = window.setInterval(() => invalidate(), 1000 / REST_FPS);
    return () => window.clearInterval(t);
  }, [invalidate]);
  return null;
}

export function PipStage({
  mood,
  quality,
  reducedMotion = false,
  lowPower = false,
  gesture,
  desk,
}: {
  mood: Mood;
  quality: Quality;
  reducedMotion?: boolean;
  /** Battery saver: Pip always runs at the slow resting pace. */
  lowPower?: boolean;
  gesture?: GestureSource;
  /** Pip's desk (inbox and folder shelf), shown while a task has files. */
  desk?: { vis: Vis; now: () => Vis };
}) {
  const hasModel = useHasModel();
  const [visible, setVisible] = useState(!document.hidden);
  const [resting, setResting] = useState(false);
  useEffect(() => {
    const on = () => setVisible(!document.hidden);
    document.addEventListener("visibilitychange", on);
    return () => document.removeEventListener("visibilitychange", on);
  }, []);
  // Full speed while Pip is doing something; after a quiet spell, a slower, gentler pace.
  useEffect(() => {
    setResting(false);
    if (mood !== "idle") return;
    const t = window.setTimeout(() => setResting(true), REST_AFTER_S * 1000);
    return () => window.clearTimeout(t);
  }, [mood]);
  const hd = quality === "hd";
  const tip = useRef(new THREE.Vector3());
  const showDesk = !!desk && desk.vis.task !== null && desk.vis.cards.length > 0 && !hasModel;
  return (
    <Canvas
      // Stop drawing when the window is hidden, so Pip costs nothing in the background,
      // and draw only a few frames a second while Pip is resting.
      frameloop={!visible ? "never" : resting || lowPower ? "demand" : "always"}
      dpr={hd ? [1, 2] : 1}
      shadows={hd}
      gl={{ antialias: hd, powerPreference: hd ? "high-performance" : "low-power" }}
      camera={{ position: [0, 1.5, 6.4], fov: 32 }}
      onCreated={({ camera }) => camera.lookAt(0, 1.05, 0)}
    >
      <ambientLight intensity={0.35} />
      <directionalLight position={[3, 5, 4]} intensity={1.6} castShadow={hd} shadow-mapSize={[2048, 2048]} />
      {/* Studio lighting built in code: no files downloaded at runtime. */}
      <Environment resolution={hd ? 256 : 64}>
        <Lightformer form="rect" intensity={2.5} position={[0, 4, 3]} scale={[6, 3, 1]} />
        <Lightformer form="rect" intensity={1.2} color="#ffd8a8" position={[-4, 1, 2]} scale={[3, 4, 1]} />
        <Lightformer form="ring" intensity={1.5} color="#bfe3ff" position={[4, 2, -2]} scale={2} />
      </Environment>
      <Suspense fallback={null}>{hasModel ? <ArtistPip mood={mood} /> : <ShapePip mood={mood} reducedMotion={reducedMotion} gesture={gesture} tip={tip} />}</Suspense>
      {showDesk && desk && <Desk vis={desk.vis} now={desk.now} tip={tip} reducedMotion={reducedMotion} />}
      <ContactShadows position={[0, 0, 0]} opacity={0.45} blur={2.6} scale={6} far={2} resolution={hd ? 1024 : 256} />
      {visible && (resting || lowPower) && <RestTicker />}
    </Canvas>
  );
}
