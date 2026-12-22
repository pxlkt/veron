//! Makes assets/avatars/tworpian, the grey Tworpian that everyone without an
//! avatar is: `bun scripts/tworpian.ts`. The shape is DEFAULT_DESIGN of the
//! Tworpians project. docs/AVATARS.md says what the folder is.
import { mkdir } from "node:fs/promises";
import * as THREE from "three";
import { type Bone, Shapes, type Triple, flat, round } from "./glb.ts";

const SCALE = 0.169;
const BODY = { radius: 0.95, up: 2.6, down: 1.25, sides: 5 };
const HEAD = { radius: 0.92, gap: 0.12 };
const EYES = { size: 0.14, spacing: 0.36, height: 0.02 };
const ARMS = { length: 1.65, width: 0.42, depth: 0.16, shoulder: 0.75 };
/** Their eyes look out from this far up and ahead of the head's middle, in
 *  meters. */
const SEES: [number, number] = [0.02, 0.09];

/** The body's facets are a touch lighter or darker by the way they face. */
const facet = (i: number) => 0.62 * (1 + 0.12 * Math.sin(((i + 0.5) / BODY.sides) * 2 * Math.PI));
const GREYS: Record<string, number> = { Skin: 0.7, Eyes: 0.02 };
for (let i = 0; i < BODY.sides; i++) GREYS[`Side ${i + 1}`] = facet(i);

const scaled = (...v: number[]) => v.map((v) => round(v * SCALE)) as Triple;

// The bones: the tip of the body is on the ground.
const waist = BODY.down;
const [out, high] = [BODY.radius * (1 - ARMS.shoulder) + 0.06 / SCALE, ARMS.shoulder * BODY.up];
const splay = Math.atan(BODY.radius / BODY.up) + 0.12;
const half = ARMS.length / 2;
const bones: Bone[] = [
  { name: "Body", above: null, at: scaled(0, waist, 0) },
  { name: "Head", above: 0, at: scaled(0, waist + BODY.up + HEAD.gap + HEAD.radius, 0) },
];
for (const [side, name] of [[1, "Left"], [-1, "Right"]] as const) {
  const along = (by: number) =>
    scaled(side * (out + Math.sin(splay) * by), waist + high - Math.cos(splay) * by, 0);
  const first = bones.length;
  bones.push(
    { name: `${name} Upper Arm`, above: 0, at: along(0) },
    { name: `${name} Forearm`, above: first, at: along(half) },
    { name: `${name} Hand`, above: first + 1, at: along(2 * half) },
  );
}

const shapes = new Shapes(bones, SCALE);
const outline = [[0, -BODY.down], [BODY.radius, 0], [0, BODY.up]];
const lathe = new THREE.LatheGeometry(outline.map(([x, y]) => new THREE.Vector2(x, y)), BODY.sides);
shapes.add(flat(lathe), 0, ({ x, z }) => {
  const turn = Math.atan2(x, z) / (2 * Math.PI);
  return `Side ${Math.floor((turn < 0 ? turn + 1 : turn) * BODY.sides) + 1}`;
});
shapes.add(new THREE.SphereGeometry(HEAD.radius, 28, 20), 1, "Skin");
for (const side of [-1, 1]) {
  // A round bead, pressed onto the head.
  const eye = new THREE.SphereGeometry(1, 16, 10);
  eye.scale(EYES.size, EYES.size * 1.15, EYES.size * 0.3);
  const to = new THREE.Vector3(side * EYES.spacing, EYES.height, 1).normalize();
  eye.applyQuaternion(new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 0, 1), to));
  eye.translate(...to.multiplyScalar(HEAD.radius).toArray());
  shapes.add(eye, 1, "Eyes");
}
const thick = ARMS.width * 0.42;
const depth = Math.min(1, ARMS.depth / (1.5 * thick));
for (const [side, bone] of [[1, 2], [-1, 5]] as const) {
  for (const [i, [top, bottom]] of [[thick, thick / 2], [thick / 2, 0]].entries()) {
    const g = new THREE.CylinderGeometry(top, bottom, half, 3, 1);
    g.translate(0, -half / 2, 0);
    g.scale(1, 1, depth);
    // One edge points out to its own side.
    g.rotateY((side * Math.PI) / 2);
    g.rotateZ(side * splay);
    shapes.add(flat(g), bone + i, "Skin");
  }
}

const [, hy, hz] = bones[1]!.at;
const arm = (name: string) => ({
  upper_arm: `${name} Upper Arm`,
  lower_arm: `${name} Forearm`,
  hand: `${name} Hand`,
});
const avatar = {
  format: 1,
  name: "Tworpian",
  model: "body.glb",
  eyes: [0, round(hy + SEES[0]), round(hz + SEES[1])],
  skeleton: { chest: "Body", head: "Head", left: arm("Left"), right: arm("Right") },
  looks: Object.fromEntries(shapes.materials().map((m) => [m, { color: [0, 0, 0].map(() => round(GREYS[m]!)) }])),
};
const folder = new URL("../../assets/avatars/tworpian/", import.meta.url);
await mkdir(folder, { recursive: true });
await Bun.write(new URL("body.glb", folder), shapes.file("Tworpian"));
await Bun.write(new URL("avatar.json", folder), `${JSON.stringify(avatar, null, 2)}\n`);
