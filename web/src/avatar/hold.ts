//! src/avatar/hold.rs: how a hand holds something: how near to the palm that
//! is, and how far each finger closes until it touches it. All of it is worked
//! out once, as things are at rest.
import { type Point, dot } from "../ui/geom.ts";
import { type Bone, CORNER, type Model, REST } from "./model.ts";
import type { Arm } from "./rig.ts";
import { ACROSS, NONE, type Turn, UP, about, add, back, frame, length, scale, sub, then, turn, unit } from "./turn.ts";

const AHEAD: Point = [0, 0, 1];
const CURL = [1.25, 1.6, 1.1];
const THUMB = [0.35, 0.5, 0.8];
const HANDLE = [0.0255, -0.02, -0.07] as const;
const TILT = 0.45;
const ALONG = 0.95;
const FINE = 0.003;
const SQUARE = 0.004;
const SOFT = 0.006;
const GIVES = 0.8;
/** Nothing is put further from where its maker had it. */
export const MOVES = 0.05;
const STEPS = 40;

/** How much each bone of each finger has curled once it touches. */
export type Closed = number[][];
export const SHUT: Closed = Array.from({ length: 5 }, () => [1, 1, 1]);
export const most = (finger: number): number[] => (finger === 0 ? THUMB : CURL);

/** How a hand that points like this is turned, closed this much, and where its
 *  wrist is from where the laser starts, for someone this small. */
export function wrist(arm: Arm, hand: number, holds: number, small: number): [Point, Turn] {
  const side = hand === 0 ? 1 : -1;
  // The palms face each other.
  const palm = frame(AHEAD, [-side, 0, 0]);
  const tilt = then(about(ACROSS, TILT * holds), palm);
  const [along, deep] = arm.reach;
  const lies = turn(tilt, [deep / small, (ALONG * along) / small, 0]);
  const [x, y, z] = HANDLE;
  return [add([side * x, y, z], lies, -1), then(tilt, back(arm.palm))];
}
/** Many points, one after the other. Flat, as there are tens of thousands of
 *  them. */
export type Points = Float32Array;
/** Points all over a model, by the bone that has the most of it there, for
 *  these bones. */
export function surface({ parts }: Model, has: (bone: number) => boolean): Map<number, Points> {
  const all = new Map<number, number[]>();
  for (const { corners, rest, indices } of parts) {
    const own = Array.from({ length: corners.length / CORNER }, (_, i) => {
      let most = 0;
      for (let k = 1; k < 4; k++) if (rest[i * REST + 12 + k]! >= rest[i * REST + 12 + most]!) most = k;
      return rest[i * REST + 8 + most]!;
    });
    const corner = (i: number): Point => [corners[i * CORNER]!, corners[i * CORNER + 1]!, corners[i * CORNER + 2]!];
    for (let t = 0; t < indices.length; t += 3) {
      const [i, j, k] = [indices[t]!, indices[t + 1]!, indices[t + 2]!];
      const bone = own[i]!;
      if (own[j] !== bone || own[k] !== bone || !has(bone)) continue;
      let at = all.get(bone);
      if (!at) all.set(bone, (at = []));
      const a = corner(i);
      const [ab, ac] = [sub(corner(j), a), sub(corner(k), a)];
      const wide = Math.max(length(ab), length(ac), length(sub(ac, ab)));
      const n = Math.min(Math.max(Math.ceil(wide / FINE), 1), 24);
      for (let u = 0; u <= n; u++)
        for (let v = 0; v <= n - u; v++)
          for (let x = 0; x < 3; x++) at.push(a[x]! + (ab[x]! * u + ac[x]! * v) / n);
    }
  }
  return new Map([...all].map(([bone, at]) => [bone, new Float32Array(at)]));
}
/** Those of all bones together. */
export function whole(parts: Map<number, Points>): Points {
  const all = new Float32Array([...parts.values()].reduce((sum, p) => sum + p.length, 0));
  let to = 0;
  for (const p of parts.values()) {
    all.set(p, to);
    to += p.length;
  }
  return all;
}
/** The same points turned, made this large and moved. */
export function moved(at: Points, by: Turn, size: number, to: Point): Points {
  const [x, y, z] = [ACROSS, UP, AHEAD].map((axis) => scale(turn(by, axis), size)) as [Point, Point, Point];
  const all = new Float32Array(at.length);
  for (let i = 0; i < at.length; i += 3) {
    const [a, b, c] = [at[i]!, at[i + 1]!, at[i + 2]!];
    for (let k = 0; k < 3; k++) all[i + k] = x[k]! * a + y[k]! * b + z[k]! * c + to[k]!;
  }
  return all;
}
/** How far out of the palm something has to go to lie on it, or null if it is
 *  nowhere over it. */
export function lift(arm: Arm, bones: Bone[], palm: Points, thing: Points): number | null {
  const turned = back(arm.palm);
  const from = scale(turn(turned, bones[arm.hand]!.at), -1);
  const square = (y: number, z: number) => Math.floor(y / SQUARE) * 65536 + Math.floor(z / SQUARE);
  const skin = new Map<number, number>();
  const own = moved(palm, turned, 1, from);
  for (let i = 0; i < own.length; i += 3) {
    // What is nearer to the wrist lies on nothing.
    if (own[i + 1]! <= arm.reach[0] * 0.25) continue;
    const place = square(own[i + 1]!, own[i + 2]!);
    skin.set(place, Math.max(skin.get(place) ?? -Infinity, own[i]!));
  }
  let by = -Infinity;
  const over = moved(thing, turned, 1, from);
  for (let i = 0; i < over.length; i += 3)
    by = Math.max(by, (skin.get(square(over[i + 1]!, over[i + 2]!)) ?? -Infinity) - over[i]!);
  return by === -Infinity ? null : by - SOFT;
}
/** Part of a finger: where it begins and what it turns round, how far it goes
 *  on and how thick it is. */
export interface Joint {
  at: Point;
  axis: Point;
  way: Point;
  thick: number;
}
/** `skin` is the hand's, by bone. */
export function joints(finger: [number, Point][], bones: Bone[], skin: Map<number, Points>): Joint[] {
  const at = (k: number) => bones[finger[k]![0]]!.at;
  const out: Joint[] = [];
  for (const [k, [bone, axis]] of finger.entries()) {
    const last = k + 1 === finger.length;
    let way = last
      ? unit(sub(at(k), k > 0 ? at(k - 1) : bones[bones[bone]!.above ?? bone]!.at))
      : sub(at(k + 1), at(k));
    const along = unit(way);
    const own = skin.get(bone) ?? new Float32Array();
    let [far, end] = [0, 0];
    for (let i = 0; i < own.length; i += 3) {
      const p = sub([own[i]!, own[i + 1]!, own[i + 2]!], at(k));
      const on = dot(p, along);
      far += length(add(p, along, -on));
      end = Math.max(end, on);
    }
    const thick = own.length ? far / (own.length / 3) : (out.at(-1)?.thick ?? 0.007);
    // Its tip is round.
    if (last) way = scale(along, Math.max(end - thick, 0.001));
    out.push({ at: at(k), axis, way, thick: thick * GIVES });
  }
  return out;
}
/** Triangles that meet have the same points there: each of them once, to a
 *  twentieth of a millimeter. */
function once(all: Points): Points {
  const seen = new Set<number>();
  const own: number[] = [];
  const place = (v: number) => Math.round(v * 2e4) + 32768;
  for (let i = 0; i < all.length; i += 3) {
    const [x, y, z] = [all[i]!, all[i + 1]!, all[i + 2]!];
    const key = (place(x) * 65536 + place(y)) * 65536 + place(z);
    if (seen.has(key)) continue;
    seen.add(key);
    own.push(x, y, z);
  }
  return new Float32Array(own);
}
/** How far a point is from a line, squared. In plain numbers, as it is asked
 *  millions of times. */
function apart(
  x: number,
  y: number,
  z: number,
  u: number,
  v: number,
  w: number,
  long: number,
): number {
  const on = (x * u + y * v + z * w) / long;
  const t = on < 0 ? 0 : on > 1 ? 1 : on;
  const dx = x - u * t;
  const dy = y - v * t;
  const dz = z - w * t;
  return dx * dx + dy * dy + dz * dz;
}
/** Whether any of these is nearer to the line than it may be. */
function meets(all: Points, limits: Float32Array, [[a, b, c], [u, v, w]]: [Point, Point]): boolean {
  const long = Math.max(u * u + v * v + w * w, 1e-12);
  for (let i = 0, k = 0; i < limits.length; i++, k += 3)
    if (apart(all[k]! - a, all[k + 1]! - b, all[k + 2]! - c, u, v, w, long) < limits[i]!) return true;
  return false;
}
/** How far the fingers of a hand close round this. Each bone stops as it
 *  touches, and those after it go on. */
export function closed(fingers: Joint[][], all: Points): Closed {
  const thing = once(all);
  return fingers.map((joints, finger) => {
    const root = joints[0];
    if (!root) return [1, 1, 1];
    const reach = joints.reduce((sum, j) => sum + length(j.way) + j.thick, 0.01);
    const close: number[] = [];
    for (let i = 0; i < thing.length; i += 3) {
      const [x, y, z] = [thing[i]!, thing[i + 1]!, thing[i + 2]!];
      if ((x - root.at[0]) ** 2 + (y - root.at[1]) ** 2 + (z - root.at[2]) ** 2 < reach * reach) close.push(x, y, z);
    }
    const near = new Float32Array(close);
    // The middle of a part, curled like this.
    const line = (curls: number[], part: number): [Point, Point] => {
      let [at, by]: [Point, Turn] = [root.at, NONE];
      for (let k = 0; k <= part; k++) {
        if (k > 0) at = add(at, turn(by, joints[k - 1]!.way), 1);
        by = then(by, about(joints[k]!.axis, most(finger)[Math.min(k, 2)]! * curls[Math.min(k, 2)]!));
      }
      return [at, turn(by, joints[part]!.way)];
    };
    const parts = Math.min(joints.length, 3);
    // As near as each may come. What was in a finger to begin with it need not
    // get out of.
    const limits = joints.slice(0, parts).map(({ thick }, k) => {
      const [[a, b, c], [u, v, w]] = line([0, 0, 0], k);
      const long = Math.max(u * u + v * v + w * w, 1e-12);
      const open = new Float32Array(near.length / 3);
      for (let i = 0; i < open.length; i++) {
        const far = apart(near[i * 3]! - a, near[i * 3 + 1]! - b, near[i * 3 + 2]! - c, u, v, w, long);
        open[i] = Math.max(Math.min(thick, Math.sqrt(far) - 0.001), 0) ** 2;
      }
      return open;
    });
    let [curls, free] = [[0, 0, 0], 0];
    for (let step = 1; step <= STEPS && free < parts; step++) {
      const next = curls.map((v, k) => (k < free ? v : step / STEPS));
      let k = parts - 1;
      while (k >= free && !meets(near, limits[k]!, line(next, k))) k--;
      if (k >= free) free = k + 1;
      else curls = next;
    }
    return curls;
  });
}
