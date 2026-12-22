//! Makes assets/controllers.glb: what someone who uses the taskbar has in their
//! hands, as others see it: `bun scripts/controllers.ts`. Each stands with where
//! its laser begins at the middle, and goes with the bone of its hand. The
//! proportions are those of a Quest 3's.
import * as THREE from "three";
import { Shapes, type Triple } from "./glb.ts";

/** In meters, for the right hand: right, up and back from the laser. */
const PLATE = { at: [0.009, 0.005, 0.0355], radius: 0.0325, thick: 0.007 };
const HANDLE: [Triple, number][] = [
  [[0.019, -0.004, 0.044], 0.0165],
  [[0.0255, -0.012, 0.058], 0.0165],
  [[0.0265, -0.026, 0.076], 0.0155],
  [[0.026, -0.0445, 0.0955], 0.0145],
];
const TRIGGER: [Triple, Triple] = [[0.007, -0.014, 0.018], [0.014, 0.015, 0.0115]];
const SQUEEZE: [Triple, Triple] = [[0.0135, -0.021, 0.062], [0.0055, 0.0075, 0.014]];
const STICK: Triple = [0.022, 0.0085, 0.026];
const BUTTONS: Triple[] = [[0.0005, 0.0085, 0.0305], [0.0105, 0.0085, 0.0435]];

const shapes = new Shapes([
  { name: "Left", above: null, at: [0, 0, 0] },
  { name: "Right", above: null, at: [0, 0, 0] },
]);
for (const [bone, side] of [[0, -1], [1, 1]] as const) {
  /** From the right hand as the desktop has its axes to this one as a model
   *  does. */
  const put = (g: THREE.BufferGeometry, [x, y, z]: Triple | number[], material: string) => {
    g.translate(x!, y!, z!);
    g.rotateY(Math.PI);
    if (side < 0) {
      g.scale(-1, 1, 1);
      // Mirrored, its triangles go round the other way.
      const { array } = g.index!;
      for (let i = 0; i < array.length; i += 3) [array[i], array[i + 1]] = [array[i + 1]!, array[i]!];
    }
    shapes.add(g, bone, material);
  };
  const { at, radius, thick } = PLATE;
  const edge = 0.0025;
  const profile = [
    [0, -thick], [radius * 0.8, -thick], [radius - edge, -thick * 0.55], [radius, 0],
    [radius - edge * 0.4, edge * 0.7], [radius - edge * 1.4, edge],
  ].map(([x, y]) => new THREE.Vector2(x, y));
  put(new THREE.LatheGeometry(profile, 32), at, "Shell");
  put(new THREE.CircleGeometry(radius - edge * 1.4, 32).rotateX(-Math.PI / 2), [at[0]!, at[1]! + edge, at[2]!], "Plate");
  put(limb(HANDLE), [0, 0, 0], "Shell");
  for (const [[middle, half], name] of [[TRIGGER, "Button"], [SQUEEZE, "Button"]] as const)
    put(new THREE.SphereGeometry(1, 14, 8).scale(...half), middle, name);
  put(new THREE.CylinderGeometry(0.0035, 0.0045, 0.006, 16), [STICK[0], STICK[1] + 0.001, STICK[2]], "Button");
  put(new THREE.SphereGeometry(0.0075, 20, 10).scale(1, 0.34, 1), [STICK[0], STICK[1] + 0.0055, STICK[2]], "Button");
  for (const button of BUTTONS)
    put(new THREE.CylinderGeometry(0.0047, 0.005, 0.0025, 20), button, "Button");
}
/** A round limb through these places, this thick at each. */
function limb(through: [Triple, number][]): THREE.BufferGeometry {
  const path = new THREE.CatmullRomCurve3(through.map(([at]) => new THREE.Vector3(...at)));
  const [along, sides] = [12, 16];
  const [at, normal, index]: [number[], number[], number[]] = [[], [], []];
  const right = new THREE.Vector3(1, 0, 0);
  /** Its ends are round: some of the rings lie past them. */
  const rings: [THREE.Vector3, number][] = [];
  const thick = (t: number) => {
    const k = t * (through.length - 1);
    const i = Math.min(Math.floor(k), through.length - 2);
    return through[i]![1] + (through[i + 1]![1] - through[i]![1]) * (k - i);
  };
  const cap = (t: number, sign: number) => {
    const [middle, way, r] = [path.getPoint(t), path.getTangent(t).multiplyScalar(sign), thick(t)];
    return [0.35, 0.65, 0.88, 1].map((s): [THREE.Vector3, number] => [
      middle.clone().addScaledVector(way, r * s),
      r * Math.sqrt(Math.max(1 - s * s, 1e-6)),
    ]);
  };
  rings.push(...cap(0, -1).reverse());
  for (let i = 0; i <= along; i++) rings.push([path.getPoint(i / along), thick(i / along)]);
  rings.push(...cap(1, 1));
  for (const [i, [middle, r]] of rings.entries()) {
    const [a, b] = [rings[Math.max(i - 1, 0)]!, rings[Math.min(i + 1, rings.length - 1)]!];
    const way = b[0].clone().sub(a[0]);
    const slope = (a[1] - b[1]) / way.length();
    way.normalize();
    const over = way.clone().cross(right).normalize();
    for (let k = 0; k < sides; k++) {
      const turn = (k / sides) * 2 * Math.PI;
      const out = right.clone().multiplyScalar(Math.cos(turn)).addScaledVector(over, Math.sin(turn));
      at.push(...middle.clone().addScaledVector(out, r).toArray());
      normal.push(...out.addScaledVector(way, slope).normalize().toArray());
      if (i === 0) continue;
      const [p, q] = [(i - 1) * sides, i * sides];
      const next = (k + 1) % sides;
      index.push(p + k, p + next, q + k, q + k, p + next, q + next);
    }
  }
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.Float32BufferAttribute(at, 3));
  g.setAttribute("normal", new THREE.Float32BufferAttribute(normal, 3));
  g.setIndex(index);
  return g;
}
const to = new URL("../../assets/controllers.glb", import.meta.url);
await Bun.write(to, shapes.file("Controllers"));
console.log(shapes.materials(), (await Bun.file(to).arrayBuffer()).byteLength);
