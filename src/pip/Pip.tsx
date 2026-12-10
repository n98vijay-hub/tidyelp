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

export type Mood = "idle" | "work" | "happy" | "talk";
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

function ArtistPip({ mood }: { mood: Mood }) {
  const group = useRef<THREE.Group>(null);
  // Draco and Meshopt decoders are off: they download code from a CDN, which the
  // app's security policy blocks. Export pip.glb without that compression.
  const { scene, animations } = useGLTF(MODEL_URL, false, false);
  const { actions } = useAnimations(animations, group);
  useEffect(() => {
    const clip = { idle: "Idle", work: "Work", happy: "Happy", talk: "Talk" }[mood];
    const action = actions[clip] ?? actions["Idle"];
    action?.reset().fadeIn(0.3).play();
    return () => {
      action?.fadeOut(0.3);
    };
  }, [mood, actions]);
  return <primitive ref={group} object={scene} />;
}

/** Stand-in Pip made from simple shapes, animated in code. */
function ShapePip({ mood }: { mood: Mood }) {
  const root = useRef<THREE.Group>(null);
  const earL = useRef<THREE.Group>(null);
  const earR = useRef<THREE.Group>(null);
  const trunk = useRef<THREE.Group>(null);
  const eyes = useRef<THREE.Group>(null);
  const mouth = useRef<THREE.Mesh>(null);

  const { skin, pink, white, dark } = useMemo(
    () => ({
      skin: new THREE.MeshPhysicalMaterial({ color: SKIN, roughness: 0.55, clearcoat: 0.25, sheen: 0.4, sheenColor: new THREE.Color("#dfe7f5") }),
      pink: new THREE.MeshPhysicalMaterial({ color: "#f2a9b8", roughness: 0.6 }),
      white: new THREE.MeshPhysicalMaterial({ color: "#ffffff", roughness: 0.15, clearcoat: 1 }),
      dark: new THREE.MeshPhysicalMaterial({ color: "#1e1e30", roughness: 0.1, clearcoat: 1 }),
    }),
    [],
  );

  useFrame(({ clock }) => {
    const t = clock.getElapsedTime();
    const r = root.current;
    if (!r) return;
    if (mood === "work") {
      r.position.y = Math.abs(Math.sin(t * 7)) * 0.12;
      r.rotation.z = Math.sin(t * 7) * 0.05;
    } else if (mood === "happy") {
      r.position.y = Math.abs(Math.sin(t * 5)) * 0.35;
      r.rotation.y = Math.sin(t * 2.5) * 0.3;
    } else {
      r.position.y = 0;
      r.rotation.z = 0;
      r.rotation.y = THREE.MathUtils.lerp(r.rotation.y, Math.sin(t * 0.4) * 0.15, 0.05);
      r.scale.set(1 + Math.sin(t * 2) * 0.01, 1 - Math.sin(t * 2) * 0.01, 1);
    }
    const flap = Math.sin(t * (mood === "work" ? 8 : 2.4)) * 0.25;
    earL.current && (earL.current.rotation.y = 0.35 + flap);
    earR.current && (earR.current.rotation.y = -0.35 - flap);
    if (trunk.current) {
      trunk.current.rotation.x = mood === "work" ? -0.9 + Math.sin(t * 7) * 0.4 : Math.sin(t * 1.5) * 0.15;
      trunk.current.rotation.z = Math.sin(t * 1.1) * 0.12;
    }
    if (eyes.current) eyes.current.scale.y = t % 4.2 < 0.12 ? 0.1 : 1;
    if (mouth.current) {
      const talking = mood !== "idle";
      mouth.current.scale.y = talking ? 0.4 + Math.abs(Math.sin(t * 14)) * 0.8 : 0.5;
    }
  });

  return (
    <group ref={root}>
      {/* body and legs */}
      <mesh material={skin} position={[0, 0.75, -0.15]} scale={[1, 0.85, 0.95]} castShadow>
        <sphereGeometry args={[0.75, 64, 64]} />
      </mesh>
      {[[-0.4, 0.25], [0.4, 0.25], [-0.35, -0.45], [0.35, -0.45]].map(([x, z], i) => (
        <mesh key={i} material={skin} position={[x, 0.22, z]} castShadow>
          <capsuleGeometry args={[0.18, 0.25, 8, 24]} />
        </mesh>
      ))}
      {/* head */}
      <group position={[0, 1.65, 0.25]}>
        <mesh material={skin} scale={[1, 0.92, 0.9]} castShadow>
          <sphereGeometry args={[0.62, 64, 64]} />
        </mesh>
        {/* ears */}
        <group ref={earL} position={[-0.55, 0.05, -0.05]}>
          <mesh material={skin} position={[-0.35, 0, 0]} scale={[0.55, 0.62, 0.08]} castShadow>
            <sphereGeometry args={[0.8, 48, 48]} />
          </mesh>
          <mesh material={pink} position={[-0.33, 0, 0.05]} scale={[0.38, 0.45, 0.03]}>
            <sphereGeometry args={[0.8, 48, 48]} />
          </mesh>
        </group>
        <group ref={earR} position={[0.55, 0.05, -0.05]}>
          <mesh material={skin} position={[0.35, 0, 0]} scale={[0.55, 0.62, 0.08]} castShadow>
            <sphereGeometry args={[0.8, 48, 48]} />
          </mesh>
          <mesh material={pink} position={[0.33, 0, 0.05]} scale={[0.38, 0.45, 0.03]}>
            <sphereGeometry args={[0.8, 48, 48]} />
          </mesh>
        </group>
        {/* eyes */}
        <group ref={eyes}>
          {[-0.22, 0.22].map((x) => (
            <group key={x} position={[x, 0.12, 0.5]}>
              <mesh material={white} scale={[1, 1.2, 0.6]}>
                <sphereGeometry args={[0.12, 32, 32]} />
              </mesh>
              <mesh material={dark} position={[0, -0.01, 0.06]} scale={[1, 1.25, 0.6]}>
                <sphereGeometry args={[0.075, 32, 32]} />
              </mesh>
              <mesh material={white} position={[0.025, 0.04, 0.11]}>
                <sphereGeometry args={[0.02, 16, 16]} />
              </mesh>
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
        <mesh ref={mouth} material={dark} position={[0.2, -0.3, 0.48]} scale={[1.4, 0.5, 0.5]}>
          <sphereGeometry args={[0.06, 24, 24]} />
        </mesh>
        {/* trunk: tapered segments that curl */}
        <group ref={trunk} position={[0, -0.12, 0.5]}>
          {[0, 1, 2, 3, 4].map((i) => (
            <mesh key={i} material={skin} position={[0, -0.14 * i, 0.06 * i - 0.004 * i * i * 6]} castShadow>
              <sphereGeometry args={[0.16 - i * 0.018, 32, 32]} />
            </mesh>
          ))}
        </group>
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

export function PipStage({ mood, quality }: { mood: Mood; quality: Quality }) {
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
  return (
    <Canvas
      // Stop drawing when the window is hidden, so Pip costs nothing in the background,
      // and draw only a few frames a second while Pip is resting.
      frameloop={!visible ? "never" : resting ? "demand" : "always"}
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
      <Suspense fallback={null}>{hasModel ? <ArtistPip mood={mood} /> : <ShapePip mood={mood} />}</Suspense>
      <ContactShadows position={[0, 0, 0]} opacity={0.45} blur={2.6} scale={6} far={2} resolution={hd ? 1024 : 256} />
      {visible && resting && <RestTicker />}
    </Canvas>
  );
}
