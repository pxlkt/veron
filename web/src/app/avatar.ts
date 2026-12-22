//! src/lobby/avatar.rs: a head that goes where theirs goes, a body that hangs
//! below it, and arms that reach for their hands as far as they can.
import shape from "../../../assets/tworpian.json";
import { type Matrix, type Point, Pose, aimed, clamp, cross, dot } from "../ui/geom.ts";
import type { Body } from "./wire.ts";

/** The middle of the head is this far below and behind the eyes. */
const EYES = [0.02, 0.09] as const;
/** Where elbows point, for the right arm: out, down and back. */
const ELBOW: Point = [0.5, -0.6, 0.6];
/** An arm never quite straightens. */
const BENT = 0.99;

const add = (a: Point, b: Point, by: number) => a.map((v, i) => v + b[i]! * by) as Point;
const unit = (v: Point): Point => {
  const length = Math.max(Math.sqrt(dot(v, v)), 1e-6);
  return v.map((v) => v / length) as Point;
};
/** A bone from `from` that hangs along -y toward `to`, its x toward `out`. */
function bone(from: Point, to: Point, out: Point): Matrix {
  const y = unit(add(from, to, -1));
  const z = unit(cross(out, y));
  const x = cross(y, z);
  return [0, 1, 2].map((i) => [x[i], y[i], z[i], from[i]]) as Matrix;
}
/** Where each part stands, for someone whose head and hands are here. Without
 *  a head there is nobody. */
export function pose(them: Body): Matrix[] | null {
  if (!them.head) return null;
  const eyes = Pose(them.head);
  const head = eyes.translateLocal(0, -EYES[0], EYES[1]);
  // They face where the head does, seen from above. Of one that looks straight
  // up or down, its top says where.
  const [back, up] = [eyes.axis(2), eyes.axis(1)];
  const facing = add(back.map((v) => -v) as Point, up, back[1]);
  const [x, y, z] = Pose(head).origin();
  const trunk = Pose(aimed([x, y - shape.head_up, z], Math.atan2(facing[0], -facing[2]), 0));
  const across = trunk.axis(0);
  const out = [head, trunk.at];
  const [wide, high] = shape.shoulder as [number, number];
  const half = shape.half_arm;
  for (const [i, side] of [-1, 1].entries()) {
    const shoulder = trunk.apply([side * wide, high, 0]);
    const hand = them.hands[i];
    const rest: Point = [Math.sin(shape.splay) * side, -Math.cos(shape.splay), 0];
    const to = hand
      ? Pose(hand).origin()
      : trunk.apply(add([side * wide, high, 0], rest, 2 * half));
    const reach = add(to, shoulder, -1);
    const along = unit(reach);
    const far = clamp(Math.sqrt(dot(reach, reach)), 0.02, 2 * half * BENT);
    const pole = add(trunk.apply([side * ELBOW[0], ELBOW[1], ELBOW[2]]), trunk.origin(), -1);
    const bend = unit(add(pole, along, -dot(pole, along)));
    const height = Math.sqrt(Math.max(half * half - (far * far) / 4, 0));
    const elbow = add(add(shoulder, along, far / 2), bend, height);
    out.push(bone(shoulder, elbow, across), bone(elbow, add(shoulder, along, far), across));
  }
  return out;
}
