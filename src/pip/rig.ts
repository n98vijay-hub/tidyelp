// PipRig: the joint names from the artist brief (docs/pip/PIP_ARTIST_BRIEF.md).
// The code-built stand-in and the artist's model both expose these names, so
// the same controllers drive either one.

import type { Object3D } from "three";

const range = (prefix: string, n: number) => Array.from({ length: n }, (_, i) => `${prefix}${String(i + 1).padStart(2, "0")}`);

export const TRUNK_JOINTS = range("trunk_", 8);

export const JOINTS = [
  "root", "hips", "spine_01", "spine_02", "spine_03", "chest",
  "neck", "head", "jaw",
  ...TRUNK_JOINTS, "trunk_tip",
  ...range("ear_L_", 3), ...range("ear_R_", 3),
  "eye_L", "eye_R",
  ...range("leg_FL_", 3), ...range("leg_FR_", 3), ...range("leg_BL_", 3), ...range("leg_BR_", 3),
  ...range("tail_", 4),
] as const;

export type JointName = (typeof JOINTS)[number];

/** The joints the controllers move. Without these, Pip still shows but holds still there. */
export const DRIVEN: JointName[] = ["head", ...(TRUNK_JOINTS as JointName[]), "ear_L_01", "ear_R_01", "eye_L", "eye_R"];

export type PipRig = { joints: Partial<Record<JointName, Object3D>>; missing: JointName[] };

/** Finds Pip's joints by name anywhere under `root`. */
export function findRig(root: Object3D): PipRig {
  const joints: Partial<Record<JointName, Object3D>> = {};
  root.traverse((o) => {
    if ((JOINTS as readonly string[]).includes(o.name) && !joints[o.name as JointName]) joints[o.name as JointName] = o;
  });
  const missing = DRIVEN.filter((j) => !joints[j]);
  return { joints, missing };
}

/** The trunk joints present, in order from base to tip. Stops at the first gap. */
export function trunkChain(rig: PipRig): Object3D[] {
  const out: Object3D[] = [];
  for (const name of TRUNK_JOINTS as JointName[]) {
    const j = rig.joints[name];
    if (!j) break;
    out.push(j);
  }
  return out;
}
