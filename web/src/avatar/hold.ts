//! src/avatar/hold.rs: how a hand holds something: how near to the palm that
//! is, and how far each finger closes until it touches it. All of it is worked
//! out once, as things are at rest.
import { type Point, dot } from "../ui/geom.ts";
import { type Bone, CORNER, type Model, REST } from "./model.ts";
import type { Arm } from "./rig.ts";
import { ACROSS, NONE, type Turn, about, add, back, frame, length, nearest, scale, sub, then, turn, unit } from "./turn.ts";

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
  const palm = frame([0, 0, 1], [-side, 0, 0]);
  const tilt = then(about(ACROSS, TILT * holds), palm);
  const [along, deep] = arm.reach;
  const lies = turn(tilt, [deep / small, (ALONG * along) / small, 0]);
  const [x, y, z] = HANDLE;
  return [add([side * x, y, z], lies, -1), then(tilt, back(arm.palm))];
}
/** Points all over a model, where these bones have the most of it, each with
 *  its bone. */
export function surface(model: Model, has: (bone: number) => boolean): [number, Point][] {
  const all: [number, Point][] = [];
  for (const { corners, rest, indices } of model.parts) {
    const bone = (i: number) => {
      let most = 0;
      for (let k = 1; k < 4; k++) if (rest[i * REST + 12 + k]! >= rest[i * REST + 12 + most]!) most = k;
      return rest[i * REST + 8 + most]!;
    };
    const at = (i: number): Point => [corners[i * CORNER]!, corners[i * CORNER + 1]!, corners[i * CORNER + 2]!];
    for (let t = 0; t < indices.length; t += 3) {
      const [i, j, k] = [indices[t]!, indices[t + 1]!, indices[t + 2]!];
      const own = bone(i);
      if (!has(own) || bone(j) !== own || bone(k) !== own) continue;
      const a = at(i);
      const [ab, ac] = [sub(at(j), a), sub(at(k), a)];
      const wide = Math.max(length(ab), length(ac), length(sub(ac, ab)));
      const n = Math.min(Math.max(Math.ceil(wide / FINE), 1), 24);
      for (let u = 0; u <= n; u++)
        for (let v = 0; v <= n - u; v++) all.push([own, add(add(a, ab, u / n), ac, v / n)]);
    }
  }
  return all;
}
/** How far out of the palm something has to go to lie on it, or null if it is
 *  nowhere over it. */
export function lift(arm: Arm, bones: Bone[], palm: Point[], thing: Point[]): number | null {
  const [hand, turned] = [bones[arm.hand]!.at, back(arm.palm)];
  const within = (p: Point) => turn(turned, sub(p, hand));
  const square = ([, y, z]: Point) => Math.floor(y / SQUARE) * 65536 + Math.floor(z / SQUARE);
  const skin = new Map<number, number>();
  for (const p of palm.map(within))
    // What is nearer to the wrist lies on nothing.
    if (p[1] > arm.reach[0] * 0.25) skin.set(square(p), Math.max(skin.get(square(p)) ?? -Infinity, p[0]));
  let by = -Infinity;
  for (const p of thing.map(within)) by = Math.max(by, (skin.get(square(p)) ?? -Infinity) - p[0]);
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
export function joints(finger: [number, Point][], bones: Bone[], skin: [number, Point][]): Joint[] {
  const at = (k: number) => bones[finger[k]![0]]!.at;
  const out: Joint[] = [];
  for (const [k, [bone, axis]] of finger.entries()) {
    const own = skin.filter(([b]) => b === bone).map(([, p]) => sub(p, at(k)));
    const last = k + 1 === finger.length;
    let way = last
      ? unit(sub(at(k), k > 0 ? at(k - 1) : bones[bones[bone]!.above ?? bone]!.at))
      : sub(at(k + 1), at(k));
    const along = unit(way);
    const far = own.reduce((sum, p) => sum + length(add(p, along, -dot(p, along))), 0);
    const thick = own.length ? far / own.length : (out.at(-1)?.thick ?? 0.007);
    // Its tip is round.
    if (last) {
      const end = own.reduce((most, p) => Math.max(most, dot(p, along)), 0);
      way = scale(along, Math.max(end - thick, 0.001));
    }
    out.push({ at: at(k), axis, way, thick: thick * GIVES });
  }
  return out;
}
/** How far the fingers of a hand close round this. Each bone stops as it
 *  touches, and those after it go on. */
export function closed(fingers: Joint[][], thing: Point[]): Closed {
  return fingers.map((joints, finger) => {
    const root = joints[0];
    if (!root) return [1, 1, 1];
    const reach = joints.reduce((sum, j) => sum + length(j.way) + j.thick, 0);
    const near = thing.filter((p) => length(sub(p, root.at)) < reach + 0.01);
    // How far each of those is from the middle of a part, curled like this.
    const far = (curls: number[], part: number): number[] => {
      let [at, by]: [Point, Turn] = [root.at, NONE];
      for (let k = 0; k <= part; k++) {
        if (k > 0) at = add(at, turn(by, joints[k - 1]!.way), 1);
        by = then(by, about(joints[k]!.axis, most(finger)[Math.min(k, 2)]! * curls[Math.min(k, 2)]!));
      }
      const end = add(at, turn(by, joints[part]!.way), 1);
      return near.map((p) => length(sub(p, nearest(p, at, end))));
    };
    const parts = Math.min(joints.length, 3);
    const open = joints.slice(0, parts).map((_, k) => far([0, 0, 0], k));
    let [curls, free] = [[0, 0, 0], 0];
    for (let step = 1; step <= STEPS && free < parts; step++) {
      const next = curls.map((v, k) => (k < free ? v : step / STEPS));
      // What was in a finger to begin with it need not get out of.
      const meets = (k: number) => {
        const { thick } = joints[k]!;
        return far(next, k).some((d, i) => d < Math.min(thick, open[k]![i]! - 0.001));
      };
      let k = parts - 1;
      while (k >= free && !meets(k)) k--;
      if (k >= free) free = k + 1;
      else curls = next;
    }
    return curls;
  });
}
