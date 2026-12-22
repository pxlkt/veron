//! What a Tworpian can have on, for scripts/tworpian.ts. Everything is made for
//! a head of radius 1 with its middle at the origin and its face toward +z, and
//! stays just outside of it. The captain hat, the wizard hat, the bow and the
//! streak are the Tworpians project's own, with fewer triangles.
import * as THREE from "three";

type Vec = [number, number, number];
/** Its shapes by material, and how those look. */
export interface Accessory {
  id: string;
  name: string;
  /** Of those with the same one, one is on at a time. */
  slot?: string;
  shapes: [string, THREE.BufferGeometry][];
}
const v = (...at: Vec) => new THREE.Vector3(...at);

/** By name, `[color, look]`. */
export const MATERIALS: Record<string, [number, string?]> = {
  White: [0xf3f1ea],
  Navy: [0x27324d],
  Black: [0x121318, "shiny"],
  Gold: [0xe7b84c, "shiny"],
  Satin: [0xff418f, "fuzzy"],
  Purple: [0x2f1b57, "fuzzy"],
  Flame: [0xd01828],
  Glitter: [0xf0c050, "shiny"],
  Wool: [0xf08a6c, "fuzzy"],
  Red: [0xd2303a, "fuzzy"],
  Fluff: [0xf7f5f0, "fuzzy"],
  Light: [0xffe9a0, "glow"],
  Gem: [0xff5f8f, "shiny"],
  Graphite: [0x33353d],
  Cushion: [0x1d1e23, "fuzzy"],
  Petal: [0xfdf7f2],
  Pollen: [0xf6c445],
};

const move = (g: THREE.BufferGeometry, ...at: Vec) => g.translate(...at);
/** All of it, turned this far round x, y and z. */
function tilt(shapes: Accessory["shapes"], ...by: Vec): Accessory["shapes"] {
  const m = new THREE.Matrix4().makeRotationFromEuler(new THREE.Euler(...by));
  for (const [, g] of shapes) g.applyMatrix4(m);
  return shapes;
}
/** From facing +z at the origin to facing away from the head out there, and
 *  turned this far round that way. */
function onto(g: THREE.BufferGeometry, out: THREE.Vector3, away: number, turn = 0): THREE.BufferGeometry {
  const z = out.clone().normalize();
  const y = v(0, 1, 0).projectOnPlane(z).normalize();
  const m = new THREE.Matrix4().makeBasis(new THREE.Vector3().crossVectors(y, z), y, z);
  return g.rotateZ(turn).applyMatrix4(m.setPosition(z.multiplyScalar(away)));
}

/** A cone along a curve, closed at its tip. */
function bent(spine: THREE.Curve<THREE.Vector3>, wide: (t: number) => number, rings: number, around: number) {
  const { normals, binormals } = spine.computeFrenetFrames(rings, false);
  const at: number[] = [];
  const index: number[] = [];
  for (let i = 0; i <= rings; i++)
    for (let j = 0; j <= around; j++) {
      const a = (j / around) * Math.PI * 2;
      const p = spine.getPointAt(i / rings);
      p.addScaledVector(normals[i]!, Math.cos(a) * wide(i / rings));
      at.push(...p.addScaledVector(binormals[i]!, Math.sin(a) * wide(i / rings)).toArray());
    }
  for (let i = 0; i < rings; i++)
    for (let j = 0; j < around; j++) {
      const [a, b] = [i * (around + 1) + j, (i + 1) * (around + 1) + j];
      index.push(a, b, a + 1, b, b + 1, a + 1);
    }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(at, 3));
  g.setIndex(index);
  g.computeVertexNormals();
  return g;
}
const curve = (...points: Vec[]) =>
  new THREE.CatmullRomCurve3(points.map((p) => v(...p)), false, "centripetal");

function captain(): Accessory["shapes"] {
  const top = new THREE.SphereGeometry(0.92, 32, 5, 0, Math.PI * 2, 0, 0.32).scale(1, 0.45, 1);
  const peak = new THREE.CylinderGeometry(0.755, 1.02, 0.13, 24, 1, true, -Math.PI / 2, Math.PI);
  return tilt([
    ["Navy", move(new THREE.CylinderGeometry(0.76, 0.76, 0.17, 32), 0, 0.79, 0)],
    ["White", move(new THREE.CylinderGeometry(0.92, 0.75, 0.2, 32), 0, 0.97, 0)],
    ["White", move(top, 0, 1.07 - 0.92 * 0.45 * Math.cos(0.32), 0)],
    ["Gold", move(new THREE.TorusGeometry(0.765, 0.022, 5, 40).rotateX(Math.PI / 2), 0, 0.86, 0)],
    ["Gold", move(new THREE.CylinderGeometry(0.11, 0.11, 0.05, 16).rotateX(Math.PI / 2), 0, 0.79, 0.77)],
    ["Black", move(peak, 0, 0.64, 0)],
  ], -0.05, 0, 0.04);
}

/** A star that faces +z. */
function star(size: number): THREE.BufferGeometry {
  const points = Array.from({ length: 10 }, (_, i) => {
    const [a, r] = [Math.PI / 2 + (i * Math.PI) / 5, (i % 2 ? 0.2 : 0.5) * size];
    return new THREE.Vector2(Math.cos(a) * r, Math.sin(a) * r);
  });
  return new THREE.ExtrudeGeometry(new THREE.Shape(points), { depth: 0.03 * size, bevelEnabled: false });
}
function wizard(): Accessory["shapes"] {
  const [seat, base] = [0.64, 0.82];
  const spine = curve([0, seat, 0], [0, 1.35, -0.04], [0.04, 1.95, -0.18], [0.2, 2.35, -0.42], [0.36, 2.42, -0.68]);
  const wide = (t: number) => base * (1 - t) ** 1.15;
  const edge = [[0.8, 0], [0.8, -0.03], [1.1, -0.05], [1.37, -0.095], [1.36, -0.07], [1.1, -0.02], [0.8, 0]];
  const brim = new THREE.LatheGeometry(edge.map(([x, y]) => new THREE.Vector2(x!, seat + y!)), 40);
  const band = new THREE.CylinderGeometry(wide(0.03) + 0.015, base + 0.015, 0.11, 32, 1, true);
  const stars = [[0.16, 0.35, 0.26], [0.33, -0.55, 0.2], [0.5, 0.15, 0.16]].map(([t, a, size]) => {
    const along = spine.getTangentAt(t!);
    const front = v(0, 0, 1).addScaledVector(along, -along.z).normalize();
    const side = new THREE.Vector3().crossVectors(along, front);
    const out = front.multiplyScalar(Math.cos(a!)).addScaledVector(side, Math.sin(a!));
    const m = new THREE.Matrix4().makeBasis(new THREE.Vector3().crossVectors(along, out), along, out);
    m.setPosition(spine.getPointAt(t!).addScaledVector(out, wide(t!) + 0.005));
    return ["Gold", star(size!).applyMatrix4(m)] as [string, THREE.BufferGeometry];
  });
  return tilt([
    ["Purple", brim],
    ["Purple", bent(spine, wide, 24, 24)],
    ["Gold", move(band, 0, seat + 0.055, 0)],
    ...stars,
  ], -0.08, 0, -0.06);
}

function bow(): Accessory["shapes"] {
  const shapes: Accessory["shapes"] = [];
  const out = v(0.5, 0.8, 0.33).normalize();
  const facing = out.clone().lerp(v(0, 0, 1), 0.2).normalize();
  const y = v(0, 1, 0).projectOnPlane(facing).normalize();
  const place = new THREE.Matrix4()
    .makeBasis(new THREE.Vector3().crossVectors(y, facing), y, facing)
    .multiply(new THREE.Matrix4().makeRotationZ(-0.35))
    .setPosition(out.multiplyScalar(1.06));
  const add = (g: THREE.BufferGeometry) => {
    g.applyMatrix4(place);
    // It lies on the head like cloth.
    const at = g.getAttribute("position");
    for (let i = 0; i < at.count; i++) {
      const p = new THREE.Vector3().fromBufferAttribute(at, i);
      if (p.length() < 1.015) at.setXYZ(i, ...p.setLength(1.015).toArray());
    }
    g.computeVertexNormals();
    shapes.push(["Satin", g]);
  };
  for (const side of [1, -1]) {
    const loop = new THREE.SphereGeometry(0.5, 24, 16);
    const at = loop.getAttribute("position");
    for (let i = 0; i < at.count; i++) {
      const u = at.getX(i) + 0.5;
      const k = 0.22 + 0.78 * Math.sin((Math.min(1, u * 1.25) * Math.PI) / 2);
      const [y, z] = [at.getY(i) * k * 0.95, at.getZ(i) * k * 0.5];
      const fold = z > 0 ? 0.35 * z * Math.exp(-((u - 0.6) ** 2) / 0.03) : 0;
      at.setXYZ(i, u * 0.56, (y + u * u * 0.12) * 0.56 * 1.28, (z - fold) * 0.56 * 0.9);
    }
    // Turned over about y, and not mirrored, so that it stays the right way out.
    if (side < 0) loop.rotateY(Math.PI);
    add(move(loop, side * 0.04, 0, 0));
    const [w, long, cut] = [0.07, 0.36, 0.06];
    const tail = [[-w, 0], [-w * 1.25, -long], [0, cut - long], [w * 1.25, -long], [w, 0]];
    const shape = new THREE.Shape(tail.map(([x, y]) => new THREE.Vector2(x, y)));
    const cloth = new THREE.ExtrudeGeometry(shape, { depth: 0.03, bevelEnabled: false });
    cloth.applyMatrix4(new THREE.Matrix4().makeRotationFromEuler(new THREE.Euler(0.25, 0, side * 0.42)));
    add(move(cloth, side * 0.02, -0.02, -0.035));
  }
  add(new THREE.SphereGeometry(0.1, 14, 10).scale(0.9, 1.15, 0.8));
  return shapes;
}

/** Drawn in angles on the head, sideways and up from the face, and bent round it. */
function streak(): Accessory["shapes"] {
  const outline = [[0, 0.28], [0.2, 0.85], [0.44, 1.85], [0.17, 1.5], [0, 1.95], [-0.17, 1.5], [-0.44, 1.85], [-0.2, 0.85]];
  const shape = new THREE.Shape(outline.map(([x, y]) => new THREE.Vector2(x, y)));
  const flat = new THREE.ShapeGeometry(shape).toNonIndexed().getAttribute("position");
  let all = Array.from({ length: flat.count }, (_, i) => new THREE.Vector2(flat.getX(i), flat.getY(i)));
  for (let k = 0; k < 3; k++) {
    const next: THREE.Vector2[] = [];
    for (let i = 0; i < all.length; i += 3) {
      const [a, b, c] = [all[i]!, all[i + 1]!, all[i + 2]!];
      const [ab, bc, ca] = [[a, b], [b, c], [c, a]].map(([p, q]) => p!.clone().lerp(q!, 0.5));
      next.push(a, ab!, ca!, ab!, b, bc!, ca!, bc!, c, ab!, bc!, ca!);
    }
    all = next;
  }
  const out = all.flatMap(({ x, y }) => [Math.sin(x), Math.cos(x) * Math.sin(y), Math.cos(x) * Math.cos(y)]);
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(out.map((v) => v * 1.012), 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(out, 3));
  return [["Flame", g]];
}

/** Round the head at this height. */
const ring = (high: number, radius: number, thick: number, tall = 1) =>
  move(new THREE.TorusGeometry(radius, thick, 10, 36).rotateX(Math.PI / 2).scale(1, tall, 1), 0, high, 0);

function beanie(): Accessory["shapes"] {
  // Knitted: it goes in and out all round.
  const knit = (g: THREE.BufferGeometry) => {
    const at = g.getAttribute("position");
    for (let i = 0; i < at.count; i++) {
      const by = 1 + 0.012 * Math.cos(Math.atan2(at.getZ(i), at.getX(i)) * 18);
      at.setXYZ(i, at.getX(i) * by, at.getY(i), at.getZ(i) * by);
    }
    g.computeVertexNormals();
    return g;
  };
  const top = new THREE.SphereGeometry(1.07, 72, 10, 0, Math.PI * 2, 0, Math.acos(0.42 / 1.07)).scale(1, 1.12, 1);
  const fold = new THREE.TorusGeometry(0.95, 0.09, 8, 72).rotateX(Math.PI / 2).scale(1, 1.7, 1);
  return tilt([
    ["Wool", knit(top)],
    ["Wool", knit(move(fold, 0, 0.5, 0))],
    ["Fluff", move(new THREE.IcosahedronGeometry(0.22, 3), 0, 1.34, 0)],
  ], -0.16, 0, 0);
}
function santa(): Accessory["shapes"] {
  const spine = curve([0, 0.5, 0], [0, 1.1, -0.03], [0.16, 1.55, -0.12], [0.55, 1.62, -0.2], [0.92, 1.28, -0.2]);
  const wide = (t: number) => 0.9 * (1 - t) ** 0.8 + 0.07 * t;
  return tilt([
    ["Red", bent(spine, wide, 24, 28)],
    ["Fluff", ring(0.54, 0.9, 0.13, 1.1)],
    ["Fluff", move(new THREE.IcosahedronGeometry(0.19, 3), 0.96, 1.2, -0.2)],
  ], -0.12, 0, 0.06);
}
function crown(): Accessory["shapes"] {
  const [points, low, high] = [6, 0.66, 0.84];
  const [n, wide] = [points * 8, (y: number) => 0.78 + (y - low) * 0.22];
  const at: number[] = [];
  for (let i = 0; i < n; i++) {
    const tall = (i: number) => high + 0.26 * Math.abs(((((i % 8) + 8) % 8) / 8) * 2 - 1);
    const p = (i: number, y: number): Vec => {
      const a = (i / n) * Math.PI * 2;
      return [Math.sin(a) * wide(y), y, Math.cos(a) * wide(y)];
    };
    const [a, b, c, d] = [p(i, low), p(i + 1, low), p(i + 1, tall(i + 1)), p(i, tall(i))];
    at.push(...a, ...b, ...c, ...a, ...c, ...d);
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(at, 3));
  // Round, although it is cut into points.
  const out = at.map((v, i) => (i % 3 === 1 ? 0 : v));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(out, 3));
  g.normalizeNormals();
  const shapes: Accessory["shapes"] = [["Gold", g], ["Gold", ring(low, 0.785, 0.035)]];
  for (let i = 0; i < points; i++) {
    const a = (i / points) * Math.PI * 2;
    const to = (r: number, y: number): Vec => [Math.sin(a) * r, y, Math.cos(a) * r];
    shapes.push(["Gold", move(new THREE.SphereGeometry(0.055, 10, 8), ...to(wide(1.12), 1.12))]);
    shapes.push(["Gem", move(new THREE.OctahedronGeometry(0.07).scale(1, 1.2, 1), ...to(wide(0.82), 0.82))]);
  }
  return tilt(shapes, -0.08, 0, -0.05);
}
const halo = (): Accessory["shapes"] => tilt([["Light", ring(1.42, 0.56, 0.055)]], -0.14, 0, 0);
function headphones(): Accessory["shapes"] {
  const band = new THREE.TorusGeometry(1.13, 0.06, 8, 40, Math.PI).scale(1, 1, 2);
  const shapes: Accessory["shapes"] = [["Graphite", band]];
  for (const side of [1, -1]) {
    const round = (radius: number, wide: number, x: number) =>
      move(new THREE.CylinderGeometry(radius, radius * 0.94, wide, 28).rotateZ((-side * Math.PI) / 2), side * x, 0, 0);
    const soft = new THREE.TorusGeometry(0.27, 0.09, 10, 28).rotateY(Math.PI / 2);
    shapes.push(["Graphite", round(0.34, 0.14, 1.14)]);
    shapes.push(["Gold", round(0.2, 0.02, 1.215)]);
    shapes.push(["Cushion", move(soft, side * 1.03, 0, 0)]);
  }
  return shapes;
}
function glasses(): Accessory["shapes"] {
  const shapes: Accessory["shapes"] = [];
  const tube = (points: Vec[], n: number) => new THREE.TubeGeometry(curve(...points), n, 0.024, 6);
  for (const side of [1, -1]) {
    const eye = v(side * 0.36, 0.02, 1);
    shapes.push(["Black", onto(new THREE.TorusGeometry(0.235, 0.03, 8, 32), eye, 1.09)]);
    // Along the side of the head, down to behind where ears would be.
    const arm = [0.6, 0.9, 1.3, 1.7, 1.95].map((a, i): Vec => {
      const y = [0.07, 0.09, 0.1, 0.06, -0.08][i]!;
      const r = Math.sqrt(1.05 ** 2 - y * y);
      return [side * Math.sin(a) * r, y, Math.cos(a) * r];
    });
    shapes.push(["Black", tube(arm, 20)]);
  }
  shapes.push(["Black", tube([[-0.14, 0.07, 1.06], [0, 0.11, 1.085], [0.14, 0.07, 1.06]], 8)]);
  return shapes;
}
function flower(): Accessory["shapes"] {
  const out = v(-0.72, 0.5, 0.5);
  const shapes: Accessory["shapes"] = [];
  for (let i = 0; i < 6; i++) {
    const petal = new THREE.SphereGeometry(0.12, 12, 8).scale(0.8, 1.15, 0.3).rotateX(0.25);
    petal.translate(0, 0.155, 0).rotateZ((i * Math.PI) / 3);
    shapes.push(["Petal", onto(petal, out, 1.05)]);
  }
  shapes.push(["Pollen", onto(new THREE.SphereGeometry(0.085, 14, 10).scale(1, 1, 0.6), out, 1.075)]);
  return shapes;
}

/** Those on the head. The first ones are the Tworpians project's. */
export const ACCESSORIES: Accessory[] = [
  { id: "captain-hat", name: "Captain Hat", slot: "hat", shapes: captain() },
  { id: "wizard-hat", name: "Wizard Hat", slot: "hat", shapes: wizard() },
  { id: "bow", name: "Bow", slot: "hat", shapes: bow() },
  { id: "streak", name: "Flame Streak", slot: "hat", shapes: streak() },
  { id: "beanie", name: "Beanie", slot: "hat", shapes: beanie() },
  { id: "santa-hat", name: "Santa Hat", slot: "hat", shapes: santa() },
  { id: "crown", name: "Crown", slot: "hat", shapes: crown() },
  { id: "halo", name: "Halo", slot: "hat", shapes: halo() },
  { id: "headphones", name: "Headphones", slot: "hat", shapes: headphones() },
  { id: "glasses", name: "Glasses", shapes: glasses() },
  { id: "flower", name: "Flower", shapes: flower() },
];
