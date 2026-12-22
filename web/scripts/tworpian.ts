//! Makes assets/avatars/tworpian, which everyone without an avatar is, with its
//! colors and accessories: `bun scripts/tworpian.ts`. It is grey until they
//! choose. The shape is DEFAULT_DESIGN of the Tworpians project. docs/AVATARS.md says what the folder is.
import { mkdir } from "node:fs/promises";
import * as THREE from "three";
import { ACCESSORIES, MATERIALS } from "./accessories.ts";
import { type Bone, Shapes, type Triple, flat, round } from "./glb.ts";

const SCALE = 0.169;
const BODY = { radius: 0.95, up: 2.6, down: 1.25, sides: 5 };
const HEAD = { radius: 0.92, gap: 0.12 };
const EYES = { size: 0.14, spacing: 0.36, height: 0.02 };
const ARMS = { length: 1.65, width: 0.42, depth: 0.16, shoulder: 0.75 };
/** Their eyes look out from this far up and ahead of the head's middle, in
 *  meters. */
const SEES: [number, number] = [0.02, 0.09];

/** The body, and the head with the arms. The first is what they have until they
 *  choose, and most are of someone in the Tworpians project. */
const COLORS: [string, string, number, number][] = [
  ["grey", "Grey", 0x9e9e9e, 0xb3b3b3],
  ["cream", "Cream", 0xf0e4cf, 0xfaf2e4],
  ["coral", "Coral", 0xffa3a0, 0xffc5c1],
  ["peach", "Peach", 0xffb48a, 0xffcfb0],
  ["yellow", "Yellow", 0xffd36e, 0xffe39c],
  ["lime", "Lime", 0xd3e88a, 0xe5f3b0],
  ["matcha", "Matcha", 0xb9d6a2, 0xd2e7c0],
  ["mint", "Mint", 0x8ff0c4, 0xb4f7dc],
  ["sky", "Sky", 0x8fdcf7, 0xa6e6fd],
  ["periwinkle", "Periwinkle", 0xa3b4ff, 0xc2cdff],
  ["blue", "Blue", 0x3f59b5, 0x566dbe],
  ["lilac", "Lilac", 0xc3a6ff, 0xd9c8ff],
  ["purple", "Purple", 0x7a55b8, 0x8d6bc4],
  ["pink", "Pink", 0xff78b4, 0xff9fcb],
  ["cocoa", "Cocoa", 0xb58a70, 0xcaa68f],
  ["midnight", "Midnight", 0x1c2335, 0x262f46],
];
const rgb = (hex: number) => [16, 8, 0].map((by) => round(((hex >> by) & 255) / 255)) as Triple;
/** The body's facets are a touch lighter or darker by the way they face. */
const facet = (i: number) => 1 + 0.12 * Math.sin(((i + 0.5) / BODY.sides) * 2 * Math.PI);
const looksOf = (body: number, head: number) => ({
  Skin: { color: rgb(head) },
  ...Object.fromEntries(
    Array.from({ length: BODY.sides }, (_, i) => {
      const color = rgb(body).map((v) => round(Math.min(v * facet(i), 1)));
      return [`Side ${i + 1}`, { color }];
    }),
  ),
});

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

/** Small gold dots all over them but the eyes, about this far apart, in
 *  meters. */
function glitter(): Shapes {
  const [apart, wide, lift] = [0.056, 0.0046, 0.0008];
  const out = new Shapes(bones);
  const eyes: THREE.Vector3[] = [];
  const skin: { corners: THREE.Vector3[]; bone: number; upTo: number }[] = [];
  let all = 0;
  for (const { material, corners, bone } of shapes.surface()) {
    if (material === "Eyes") {
      eyes.push(...corners);
      continue;
    }
    all += new THREE.Triangle(...(corners as [THREE.Vector3, THREE.Vector3, THREE.Vector3])).getArea();
    skin.push({ corners, bone, upTo: all });
  }
  // The same ones every time.
  let seed = 3;
  const chance = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const dots: THREE.Vector3[] = [];
  for (let i = 0; i < 6000; i++) {
    const at = chance() * all;
    const { corners, bone } = skin.find((t) => t.upTo >= at)!;
    const [a, b, c] = corners as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
    let [u, v] = [chance(), chance()];
    if (u + v > 1) [u, v] = [1 - u, 1 - v];
    const p = a.clone().addScaledVector(b.clone().sub(a), u).addScaledVector(c.clone().sub(a), v);
    if (dots.some((d) => d.distanceTo(p) < apart) || eyes.some((e) => e.distanceTo(p) < 2 * wide)) continue;
    dots.push(p.clone());
    const normal = b.clone().sub(a).cross(c.clone().sub(a)).normalize();
    const dot = new THREE.CircleGeometry(wide, 8);
    dot.applyQuaternion(new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 0, 1), normal));
    p.addScaledVector(normal, lift).sub(new THREE.Vector3(...bones[bone]!.at));
    out.add(dot.translate(...p.toArray()), bone, "Glitter");
  }
  return out;
}
const worn = [
  ...ACCESSORIES.map(({ shapes, ...item }) => {
    const all = new Shapes(bones, HEAD.radius * SCALE);
    for (const [material, shape] of shapes) all.add(shape, 1, material);
    return { ...item, all };
  }),
  { id: "glitter", name: "Glitter", all: glitter() },
];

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
  looks: { Eyes: { color: [0.02, 0.02, 0.02] }, ...looksOf(COLORS[0]![2], COLORS[0]![3]) },
  wardrobe: [
    ...COLORS.map(([id, name, body, head]) => ({
      id,
      name,
      kind: "color",
      swatch: rgb(body),
      looks: looksOf(body, head),
    })),
    ...worn.map(({ all, id, name, ...slot }) => ({
      id,
      name,
      kind: "accessory",
      ...slot,
      model: `${id}.glb`,
      looks: Object.fromEntries(
        all.materials().map((m) => {
          const [color, look = "plain"] = MATERIALS[m]!;
          // Some are open, and seen from inside.
          return [m, { color: rgb(color), look, thin: true }];
        }),
      ),
    })),
  ],
};
const folder = new URL("../../assets/avatars/tworpian/", import.meta.url);
await mkdir(folder, { recursive: true });
await Bun.write(new URL("body.glb", folder), shapes.file("Tworpian"));
for (const { id, name, all } of worn) await Bun.write(new URL(`${id}.glb`, folder), all.file(name));
await Bun.write(new URL("avatar.json", folder), `${JSON.stringify(avatar, null, 2)}\n`);
