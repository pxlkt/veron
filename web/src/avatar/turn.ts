//! src/avatar/turn.rs: rotations as unit quaternions, x, y, z, w.
import { type Point, cross, dot } from "../ui/geom.ts";

export type Turn = [number, number, number, number];
export const NONE: Turn = [0, 0, 0, 1];
export const UP: Point = [0, 1, 0];
export const ACROSS: Point = [1, 0, 0];

/** `a` and `by` times `b`. */
export const add = (a: Point, b: Point, by: number): Point => [
  a[0] + b[0] * by,
  a[1] + b[1] * by,
  a[2] + b[2] * by,
];
export const sub = (a: Point, b: Point): Point => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const scale = (v: Point, by: number): Point => [v[0] * by, v[1] * by, v[2] * by];
export const length = (v: Point): number => Math.sqrt(dot(v, v));
export const unit = (v: Point): Point => scale(v, 1 / Math.max(length(v), 1e-6));
export const lerp = (a: Point, b: Point, t: number): Point => add(a, sub(b, a), t);
/** First `b`, then `a`. */
export function then(a: Turn, b: Turn): Turn {
  const [ax, ay, az, aw] = a;
  const [bx, by, bz, bw] = b;
  return [
    aw * bx + ax * bw + ay * bz - az * by,
    aw * by - ax * bz + ay * bw + az * bx,
    aw * bz + ax * by - ay * bx + az * bw,
    aw * bw - ax * bx - ay * by - az * bz,
  ];
}
export const back = ([x, y, z, w]: Turn): Turn => [-x, -y, -z, w];
export function turn([x, y, z, w]: Turn, v: Point): Point {
  const a = 2 * (y * v[2] - z * v[1]);
  const b = 2 * (z * v[0] - x * v[2]);
  const c = 2 * (x * v[1] - y * v[0]);
  return [
    v[0] + a * w + (y * c - z * b),
    v[1] + b * w + (z * a - x * c),
    v[2] + c * w + (x * b - y * a),
  ];
}
/** Round a unit axis, in radians. */
export function about(axis: Point, angle: number): Turn {
  const [s, c] = [Math.sin(angle / 2), Math.cos(angle / 2)];
  return [axis[0] * s, axis[1] * s, axis[2] * s, c];
}
/** The shortest turn that takes one unit direction to another. */
export function between(a: Point, b: Point): Turn {
  const d = dot(a, b);
  if (d < -0.9999) return about(unit(cross(a, Math.abs(a[0]) < 0.9 ? ACROSS : UP)), Math.PI);
  const [x, y, z] = cross(a, b);
  return whole([x, y, z, 1 + d]);
}
function whole([x, y, z, w]: Turn): Turn {
  const l = Math.max(Math.sqrt(x * x + y * y + z * z + w * w), 1e-9);
  return [x / l, y / l, z / l, w / l];
}
/** Part of the way from one turn to another. */
export function mix(a: Turn, b: Turn, t: number): Turn {
  const near = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
  const sign = near < 0 ? -1 : 1;
  const part = (i: 0 | 1 | 2 | 3) => a[i] + (b[i] * sign - a[i]) * t;
  return whole([part(0), part(1), part(2), part(3)]);
}
/** The turn whose x, y and z axes are these. */
export function axes(x: Point, y: Point, z: Point): Turn {
  const trace = x[0] + y[1] + z[2];
  if (trace > 0) return whole([y[2] - z[1], z[0] - x[2], x[1] - y[0], 1 + trace]);
  if (x[0] > y[1] && x[0] > z[2])
    return whole([1 + x[0] - y[1] - z[2], x[1] + y[0], z[0] + x[2], y[2] - z[1]]);
  if (y[1] > z[2]) return whole([x[1] + y[0], 1 + y[1] - x[0] - z[2], y[2] + z[1], z[0] - x[2]]);
  return whole([z[0] + x[2], y[2] + z[1], 1 + z[2] - x[0] - y[1], x[1] - y[0]]);
}
/** How something stands that points along `along`, its side toward `side`. */
export function frame(along: Point, side: Point): Turn {
  const y = unit(along);
  const z = unit(cross(side, y));
  return axes(cross(y, z), y, z);
}
/** How much of a turn is round this unit axis. */
export function twist(q: Turn, axis: Point): Turn {
  const along = q[0] * axis[0] + q[1] * axis[1] + q[2] * axis[2];
  if (along * along + q[3] * q[3] < 1e-6) return NONE;
  return whole([axis[0] * along, axis[1] * along, axis[2] * along, q[3]]);
}
/** The point nearest to `p` on the line from `a` to `b`. */
export function nearest(p: Point, a: Point, b: Point): Point {
  const ab = sub(b, a);
  const t = dot(sub(p, a), ab) / Math.max(dot(ab, ab), 1e-9);
  return add(a, ab, Math.min(Math.max(t, 0), 1));
}
