//! Makes assets/avatars/tworpian, the grey Tworpian that everyone without an
//! avatar is: `bun scripts/tworpian.ts`. The shape is DEFAULT_DESIGN of the
//! Tworpians project. docs/AVATARS.md says what the folder is.
import { mkdir } from "node:fs/promises";
import * as THREE from "three";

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

type Triple = [number, number, number];
interface Corner {
  at: Triple;
  normal: Triple;
  bone: number;
}
/** By material, three corners for each triangle. */
const triangles = new Map<string, Corner[]>();
const round = (v: number) => Math.round(v * 1e5) / 1e5 + 0;
const scaled = (...v: number[]) => v.map((v) => round(v * SCALE)) as Triple;
/** Adds a shape that goes with this bone, moved to where the bone is. */
function add(
  geometry: THREE.BufferGeometry,
  bone: number,
  material: string | ((middle: THREE.Vector3) => string),
): void {
  const g = geometry.index ? geometry.toNonIndexed() : geometry;
  const [at, normal] = [g.getAttribute("position"), g.getAttribute("normal")];
  const [x, y, z] = bones[bone]!.at;
  for (let i = 0; i < at.count; i += 3) {
    const corners = [i, i + 1, i + 2].map((k) => new THREE.Vector3().fromBufferAttribute(at, k));
    const [a, b, c] = corners as [THREE.Vector3, THREE.Vector3, THREE.Vector3];
    if (b.clone().sub(a).cross(c.clone().sub(a)).length() < 1e-9) continue;
    const middle = a.clone().add(b).add(c).divideScalar(3);
    const name = typeof material === "string" ? material : material(middle);
    if (!triangles.has(name)) triangles.set(name, []);
    for (const [k, v] of corners.entries()) {
      const n = new THREE.Vector3().fromBufferAttribute(normal, i + k);
      const [px, py, pz] = scaled(v.x, v.y, v.z);
      triangles.get(name)!.push({
        at: [round(px + x), round(py + y), round(pz + z)],
        normal: [round(n.x), round(n.y), round(n.z)],
        bone,
      });
    }
  }
}
function flat(g: THREE.BufferGeometry): THREE.BufferGeometry {
  const out = g.toNonIndexed();
  out.computeVertexNormals();
  return out;
}

// The bones: the tip of the body is on the ground.
const waist = BODY.down;
const [out, high] = [BODY.radius * (1 - ARMS.shoulder) + 0.06 / SCALE, ARMS.shoulder * BODY.up];
const splay = Math.atan(BODY.radius / BODY.up) + 0.12;
const half = ARMS.length / 2;
const bones: { name: string; above: number | null; at: Triple }[] = [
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

const outline = [[0, -BODY.down], [BODY.radius, 0], [0, BODY.up]];
const lathe = new THREE.LatheGeometry(outline.map(([x, y]) => new THREE.Vector2(x, y)), BODY.sides);
add(flat(lathe), 0, ({ x, z }) => {
  const turn = Math.atan2(x, z) / (2 * Math.PI);
  return `Side ${Math.floor((turn < 0 ? turn + 1 : turn) * BODY.sides) + 1}`;
});
add(new THREE.SphereGeometry(HEAD.radius, 28, 20), 1, "Skin");
for (const side of [-1, 1]) {
  // A round bead, pressed onto the head.
  const eye = new THREE.SphereGeometry(1, 16, 10);
  eye.scale(EYES.size, EYES.size * 1.15, EYES.size * 0.3);
  const to = new THREE.Vector3(side * EYES.spacing, EYES.height, 1).normalize();
  eye.applyQuaternion(new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 0, 1), to));
  eye.translate(...to.multiplyScalar(HEAD.radius).toArray());
  add(eye, 1, "Eyes");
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
    add(flat(g), bone + i, "Skin");
  }
}

// ---- glTF ----
const chunks: Uint8Array[] = [];
let size = 0;
const [bufferViews, accessors]: [object[], object[]] = [[], []];
function store(data: Float32Array | Uint16Array | Uint8Array, type: string, count: number, more = {}): number {
  const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  const padded = new Uint8Array((bytes.length + 3) & ~3);
  padded.set(bytes);
  bufferViews.push({ buffer: 0, byteOffset: size, byteLength: bytes.length });
  chunks.push(padded);
  size += padded.length;
  const componentType = data instanceof Float32Array ? 5126 : data instanceof Uint16Array ? 5123 : 5121;
  accessors.push({ bufferView: bufferViews.length - 1, componentType, type, count, ...more });
  return accessors.length - 1;
}
const materials = [...triangles.keys()].sort();
const primitives = materials.map((name, material) => {
  const [corners, places, indices]: [Corner[], Map<string, number>, number[]] = [[], new Map(), []];
  for (const c of triangles.get(name)!) {
    const key = JSON.stringify(c);
    if (!places.has(key)) places.set(key, corners.push(c) - 1);
    indices.push(places.get(key)!);
  }
  const n = corners.length;
  const all = (k: 0 | 1 | 2) => corners.map((c) => c.at[k]);
  const bounds = {
    min: [Math.min(...all(0)), Math.min(...all(1)), Math.min(...all(2))].map(Math.fround),
    max: [Math.max(...all(0)), Math.max(...all(1)), Math.max(...all(2))].map(Math.fround),
  };
  return {
    material,
    indices: store(new Uint16Array(indices), "SCALAR", indices.length),
    attributes: {
      POSITION: store(new Float32Array(corners.flatMap((c) => c.at)), "VEC3", n, bounds),
      NORMAL: store(new Float32Array(corners.flatMap((c) => c.normal)), "VEC3", n),
      JOINTS_0: store(new Uint8Array(corners.flatMap((c) => [c.bone, 0, 0, 0])), "VEC4", n),
      WEIGHTS_0: store(new Float32Array(corners.flatMap(() => [1, 0, 0, 0])), "VEC4", n),
    },
  };
});
const nodes = bones.map(({ name, above, at }, i) => {
  const from = above === null ? [0, 0, 0] : bones[above]!.at;
  const children = bones.flatMap((b, k) => (b.above === i ? [k] : []));
  return { name, translation: at.map((v, k) => round(v - from[k]!)), ...(children.length ? { children } : {}) };
});
const binds = bones.flatMap(({ at: [x, y, z] }) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1]);
const gltf = {
  asset: { version: "2.0", generator: "veron" },
  scene: 0,
  scenes: [{ nodes: [0, bones.length] }],
  nodes: [...nodes, { name: "Tworpian", mesh: 0, skin: 0 }],
  skins: [{ joints: bones.map((_, i) => i), inverseBindMatrices: store(new Float32Array(binds), "MAT4", bones.length) }],
  materials: materials.map((name) => ({ name })),
  meshes: [{ name: "Tworpian", primitives }],
  accessors,
  bufferViews,
  buffers: [{ byteLength: size }],
};
const text = new TextEncoder().encode(JSON.stringify(gltf));
const json = new Uint8Array((text.length + 3) & ~3).fill(0x20);
json.set(text);
const words = (...v: number[]) => new Uint8Array(new Uint32Array(v).buffer);
const glb = [
  words(0x46546c67, 2, 28 + json.length + size),
  words(json.length, 0x4e4f534a),
  json,
  words(size, 0x004e4942),
  ...chunks,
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
  looks: Object.fromEntries(materials.map((m) => [m, { color: [0, 0, 0].map(() => round(GREYS[m]!)) }])),
};
const folder = new URL("../../assets/avatars/tworpian/", import.meta.url);
await mkdir(folder, { recursive: true });
await Bun.write(new URL("body.glb", folder), new Blob(glb as BlobPart[]));
await Bun.write(new URL("avatar.json", folder), `${JSON.stringify(avatar, null, 2)}\n`);
