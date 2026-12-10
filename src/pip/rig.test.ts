import { describe, expect, it } from "vitest";
import * as THREE from "three";
import { findRig, JOINTS, trunkChain } from "./rig";

function named(name: string, parent: THREE.Object3D) {
  const g = new THREE.Group();
  g.name = name;
  parent.add(g);
  return g;
}

describe("Pip's rig", () => {
  it("lists every joint the artist brief names", () => {
    expect(JOINTS).toContain("trunk_08");
    expect(JOINTS).toContain("ear_R_03");
    expect(JOINTS).toContain("leg_BL_02");
    expect(JOINTS).toContain("tail_04");
    expect(new Set(JOINTS).size).toBe(JOINTS.length);
  });

  it("finds nested joints and the trunk in order", () => {
    const root = new THREE.Group();
    const head = named("head", root);
    let parent: THREE.Object3D = head;
    for (let i = 1; i <= 8; i++) parent = named(`trunk_0${i}`, parent);
    named("eye_L", head);
    named("eye_R", head);
    named("ear_L_01", head);
    named("ear_R_01", head);
    const rig = findRig(root);
    expect(rig.missing).toEqual([]);
    expect(trunkChain(rig).map((j) => j.name)).toEqual(["trunk_01", "trunk_02", "trunk_03", "trunk_04", "trunk_05", "trunk_06", "trunk_07", "trunk_08"]);
  });

  it("reports what a model is missing instead of failing", () => {
    const root = new THREE.Group();
    named("head", root);
    named("trunk_01", root);
    named("trunk_03", root);
    const rig = findRig(root);
    expect(rig.missing).toContain("eye_L");
    expect(trunkChain(rig).map((j) => j.name)).toEqual(["trunk_01"]);
  });
});
