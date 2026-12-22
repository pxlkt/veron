//! Makes assets/tworpian.json, the grey Tworpian that stands in for everyone in
//! a lobby: `bun scripts/tworpian.ts`. The shape is DEFAULT_DESIGN of the
//! Tworpians project. Here they face -z, as a head's pose does, so their left
//! is -x. Each part hangs from the joint it turns about, in meters.
import * as THREE from "three";

const SCALE = 0.169;
const BODY = { radius: 0.95, up: 2.6, down: 1.25, sides: 5 };
const HEAD = { radius: 0.92, gap: 0.12 };
const EYES = { size: 0.14, spacing: 0.36, height: 0.02 };
const ARMS = { length: 1.65, width: 0.42, depth: 0.16, shoulder: 0.75 };

/** What the skin is made of: one texel each. The body's facets come after
 *  these, a touch lighter or darker by the way they face. */
const [SKIN, EYE, FACETS] = [0, 1, 2];
const grey = (v: number) => Math.round(v * 255);
const facet = (i: number) => 0.62 * (1 + 0.12 * Math.sin(((i + 0.5) / BODY.sides) * 2 * Math.PI));
const palette = [0.7, 0.02, ...Array.from({ length: BODY.sides }, (_, i) => facet(i))].map(grey);

interface Part {
  /** Position, normal and texture coordinate. */
  vertices: number[];
  indices: number[];
}
const round = (v: number) => Math.round(v * 1e5) / 1e5 + 0;
/** `texel` of the triangle's middle, before it is turned round. */
function part(geometry: THREE.BufferGeometry, texel: (middle: THREE.Vector3) => number): Part {
  const g = geometry.index ? geometry : geometry.clone().setIndex([...Array(geometry.getAttribute("position").count).keys()]);
  const [at, normal] = [g.getAttribute("position"), g.getAttribute("normal")];
  const [out, seen]: [Part, Map<string, number>] = [{ vertices: [], indices: [] }, new Map()];
  const list = g.index!.array;
  for (let i = 0; i < list.length; i += 3) {
    const [a, b, c] = [0, 1, 2].map((k) => new THREE.Vector3().fromBufferAttribute(at, list[i + k]!));
    const area = b!.clone().sub(a!).cross(c!.clone().sub(a!)).length();
    if (area < 1e-9) continue;
    const u = (texel(a!.clone().add(b!).add(c!).divideScalar(3)) + 0.5) / palette.length;
    for (let k = 0; k < 3; k++) {
      const v = list[i + k]!;
      const p = [-at.getX(v), at.getY(v), -at.getZ(v)].map((v) => round(v * SCALE));
      const n = [-normal.getX(v), normal.getY(v), -normal.getZ(v)].map(round);
      const vertex = [...p, ...n, round(u), 0.5];
      const key = vertex.join();
      if (!seen.has(key)) {
        seen.set(key, out.vertices.length / 8);
        out.vertices.push(...vertex);
      }
      out.indices.push(seen.get(key)!);
    }
  }
  return out;
}
function flat(g: THREE.BufferGeometry): THREE.BufferGeometry {
  const out = g.toNonIndexed();
  out.computeVertexNormals();
  return out;
}
function body(): Part {
  const outline = [[0, -BODY.down], [BODY.radius, 0], [0, BODY.up]];
  const lathe = new THREE.LatheGeometry(outline.map(([x, y]) => new THREE.Vector2(x, y)), BODY.sides);
  const side = ({ x, z }: THREE.Vector3) => {
    const turn = Math.atan2(x, z) / (2 * Math.PI);
    return FACETS + Math.floor((turn < 0 ? turn + 1 : turn) * BODY.sides);
  };
  return part(flat(lathe), side);
}
function join(parts: Part[]): Part {
  const out: Part = { vertices: [], indices: [] };
  for (const { vertices, indices } of parts) {
    const from = out.vertices.length / 8;
    out.vertices.push(...vertices);
    out.indices.push(...indices.map((i) => i + from));
  }
  return out;
}
function head(): Part {
  const ball = new THREE.SphereGeometry(HEAD.radius, 28, 20);
  const eyes = [-1, 1].map((side) => {
    // A round bead, pressed onto the head.
    const eye = new THREE.SphereGeometry(1, 16, 10);
    eye.scale(EYES.size, EYES.size * 1.15, EYES.size * 0.3);
    const to = new THREE.Vector3(side * EYES.spacing, EYES.height, 1).normalize();
    const turn = new THREE.Quaternion().setFromUnitVectors(new THREE.Vector3(0, 0, 1), to);
    eye.applyQuaternion(turn);
    eye.translate(...to.multiplyScalar(HEAD.radius).toArray());
    return part(eye, () => EYE);
  });
  return join([part(ball, () => SKIN), ...eyes]);
}
const thick = ARMS.width * 0.42;
const depth = Math.min(1, ARMS.depth / (1.5 * thick));
const half = ARMS.length / 2;
/** One edge of an arm points out to its own side. */
function arm(top: number, bottom: number, side: number): Part {
  const g = new THREE.CylinderGeometry(top, bottom, half, 3, 1);
  g.translate(0, -half / 2, 0);
  g.scale(1, 1, depth);
  g.rotateY((side * Math.PI) / 2);
  return part(flat(g), () => SKIN);
}
const shoulder = ARMS.shoulder * BODY.up;
const at = (v: number) => round(v * SCALE);
const out = {
  palette,
  // Up from the waist to the head's middle and the shoulders, and out to them.
  head_up: at(BODY.up + HEAD.gap + HEAD.radius),
  shoulder: [at(BODY.radius * (1 - ARMS.shoulder) + 0.06), at(shoulder)],
  // How far out from straight down the arms hang.
  splay: round(Math.atan(BODY.radius / BODY.up) + 0.12),
  half_arm: at(half),
  parts: {
    head: head(),
    body: body(),
    upper: [arm(thick, thick / 2, 1), arm(thick, thick / 2, -1)],
    fore: [arm(thick / 2, 0, 1), arm(thick / 2, 0, -1)],
  },
};
await Bun.write(new URL("../../assets/tworpian.json", import.meta.url), JSON.stringify(out));
