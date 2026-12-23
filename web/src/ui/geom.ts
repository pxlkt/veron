//! src/geom.rs
import type { Matrix, Placement as Placed, Row } from "../contract.ts";
export type { Matrix } from "../contract.ts";

export type Point = [number, number, number];
export type Pair = [number, number];
export const PIXELS_PER_METER = 1200;
export const M = 1 / PIXELS_PER_METER;
export const CENTER: Point = [0, 1.45, 0];
export const OUTPUT: Pair = [1920, 1080];
export const PI = Math.PI;
export const TAU = Math.PI * 2;
/** Which of two surfaces is in front where they share a plane. */
export const ZOrder = ["Room", "Zone", "Window", "Chrome", "Held", "Raised", "Shell", "Word"] as const;
export type ZOrder = (typeof ZOrder)[number];
export function pixels(size: Pair): Pair {
  return [round(size[0]), round(size[1])];
  function round(n: number) {
    // A single's precision, or a half may go the other way.
    return Math.max(Math.round(Math.fround(n * PIXELS_PER_METER)), 1);
  }
}
/** `Pose(m).then(inner)` reads as it does in Rust. */
export const Pose = (at: Matrix): PoseOf => new PoseOf(at);
const three = <T>(f: (i: number) => T): [T, T, T] => [f(0), f(1), f(2)];
const matrix = (f: (i: number) => Row): Matrix => three(f);
class PoseOf {
  constructor(readonly at: Matrix) {}
  translateLocal(x: number, y: number, z: number): Matrix {
    return matrix((i) => {
      const r = this.at[i]!;
      return [r[0], r[1], r[2], r[3] + r[0] * x + r[1] * y + r[2] * z];
    });
  }
  axis(i: number): Point {
    return three((k) => this.at[k]![i]!);
  }
  origin(): Point {
    return this.axis(3);
  }
  /** A point in this frame, in the outer one. */
  apply(p: Point): Point {
    return three((i) => {
      const r = this.at[i]!;
      return r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3];
    });
  }
  /** This frame followed by `inner`, which is given relative to it. */
  then(inner: Matrix): Matrix {
    return matrix((i) => {
      const a = this.at[i]!;
      const cell = (j: number) =>
        a[0] * inner[0][j]! + a[1] * inner[1][j]! + a[2] * inner[2][j]! + (j === 3 ? a[3] : 0);
      return [cell(0), cell(1), cell(2), cell(3)];
    });
  }
  /** How large what is in this frame is outside of it: 1 for a rigid one, as
   *  nearly all are. */
  scale(): number {
    const x = this.axis(0);
    const k = Math.sqrt(dot(x, x));
    // Rounding makes nothing larger.
    return Math.abs(k - 1) < 1e-4 ? 1 : k;
  }
  /** This and all in it, so many times as large and as far from the origin. */
  times(k: number): Matrix {
    return this.at.map((row) => row.map((v) => v * k)) as Matrix;
  }
  /** The same place, and all in it so many times as large. */
  sized(k: number): Matrix {
    return this.at.map(([x, y, z, at]) => [x * k, y * k, z * k, at]) as Matrix;
  }
  /** The inverse of a transform that only moves, turns and scales alike all
   *  ways. */
  inverse(): Matrix {
    const o = this.origin();
    const k = 1 / this.scale() ** 2;
    return matrix((i) => {
      const r = this.axis(i).map((v) => v * k) as Point;
      return [...r, -dot(r, o)];
    });
  }
  /** This pose turned about its origin to face `eyes`, level across for
   *  someone whose up is `up`. */
  facing(eyes: Point, up: Point): Matrix {
    const unit = (v: Point): Point | null => {
      const length = Math.sqrt(dot(v, v));
      return length > 0.05 ? three((i) => v[i]! / length) : null;
    };
    const o = this.origin();
    const z = unit(three((i) => eyes[i]! - o[i]!));
    if (!z) return this.at;
    const x = unit(cross(up, z)) ?? unit(cross(this.axis(1), z));
    if (!x) return this.at;
    const y = cross(z, x);
    return matrix((i) => [x[i]!, y[i]!, z[i]!, o[i]!]);
  }
  /** This pose with what rounding has added up in its axes taken out, and any
   *  scale. */
  squared(): Matrix {
    const unit = (v: Point): Point => {
      const length = Math.sqrt(dot(v, v));
      return three((i) => v[i]! / length);
    };
    const z = unit(this.axis(2));
    const x = unit(cross(this.axis(1), z));
    const [y, o] = [cross(z, x), this.origin()];
    return matrix((i) => [x[i]!, y[i]!, z[i]!, o[i]!]);
  }
  /** The turn that takes this pose's orientation to `to`'s, as a unit axis
   *  and an angle, the short way round. */
  turnTo(to: Matrix): [Point, number] {
    const b = Pose(to);
    const d = (i: number, j: number) =>
      [0, 1, 2].reduce((sum, k) => sum + b.axis(k)[i]! * this.axis(k)[j]!, 0);
    const trace = d(0, 0) + d(1, 1) + d(2, 2);
    const skew: Point = [d(2, 1) - d(1, 2), d(0, 2) - d(2, 0), d(1, 0) - d(0, 1)];
    const length = Math.sqrt(dot(skew, skew));
    if (length < 1e-7) return [[0, 1, 0], 0];
    return [three((i) => skew[i]! / length), Math.atan2(length, trace - 1)];
  }
  /** The pose a fraction `t` of the way to `to`. */
  blend(to: Matrix, t: number): Matrix {
    const [axis, angle] = this.turnTo(to);
    const [a, b] = [this.origin(), Pose(to).origin()];
    const m = this.about(a, axis, angle * t);
    for (let i = 0; i < 3; i++) m[i]![3] = a[i]! + t * (b[i]! - a[i]!);
    return m;
  }
  /** The pose turned by `angle` about `axis`, a unit vector, through
   *  `pivot`. */
  about(pivot: Point, axis: Point, angle: number): Matrix {
    const [sin, cos] = [Math.sin(angle), Math.cos(angle)];
    const turn = (v: Point): Point => {
      const along = dot(axis, v) * (1 - cos);
      const side = cross(axis, v);
      return three((i) => v[i]! * cos + side[i]! * sin + axis[i]! * along);
    };
    const origin = this.origin();
    const columns = three((i) => turn(this.axis(i)));
    const arm = turn(three((i) => origin[i]! - pivot[i]!));
    return matrix((i) => [
      columns[0][i]!,
      columns[1][i]!,
      columns[2][i]!,
      pivot[i]! + arm[i]!,
    ]);
  }
  /** This pose as seen from `frame`. In a frame that is scaled it is no longer
   *  rigid: see `squared`. */
  within(frame: Matrix): Matrix {
    const [f, origin] = [Pose(frame), this.origin()];
    const offset = three((i) => origin[i]! - frame[i]![3]);
    const k = 1 / f.scale() ** 2;
    return matrix((i) => {
      const row = f.axis(i).map((v) => v * k) as Point;
      return [
        dot(row, this.axis(0)),
        dot(row, this.axis(1)),
        dot(row, this.axis(2)),
        dot(row, offset),
      ];
    });
  }
  rayPlane(panel: Matrix): [number, Pair] | null {
    const ray = this.at;
    const along = (axis: number, dir: boolean) =>
      [0, 1, 2].reduce(
        (sum, i) =>
          sum + panel[i]![axis]! * (dir ? -ray[i]![2] : ray[i]![3] - panel[i]![3]),
        0,
      );
    const dz = along(2, true);
    if (dz >= -1e-5) return null;
    const t = -along(2, false) / dz;
    if (t <= 0) return null;
    const local = (i: number) => along(i, false) + t * along(i, true);
    return [t, [local(0), -local(1)]];
  }
}
/** `Pose::aimed` in Rust: a pose at `origin` that is level across, facing
 *  back along bearing `yaw` and tipped to face down from `rise` up. */
export function aimed(origin: Point, yaw: number, rise: number): Matrix {
  const [s, c, sr, cr] = [Math.sin(yaw), Math.cos(yaw), Math.sin(rise), Math.cos(rise)];
  return [
    [c, -s * sr, -s * cr, origin[0]],
    [0, cr, -sr, origin[1]],
    [s, c * sr, c * cr, origin[2]],
  ];
}
/** `Placement::hit` in Rust: where a ray first meets the front of it. */
export function hit(place: Placed, ray: Matrix): [number, Pair] | null {
  const local = Pose(ray).within(place.pose);
  const o = Pose(local).origin();
  const d: Point = three((i) => -local[i]![2]);
  const [w, h] = place.size;
  const inside = (t: number, x: number): [number, Pair] | null => {
    const y = -(o[1] + t * d[1]);
    return t > 0 && Math.abs(x) <= w / 2 && Math.abs(y) <= h / 2 ? [t, [x, y]] : null;
  };
  if (place.curve <= 0) {
    if (d[2] >= -1e-5) return null;
    const t = -o[2] / d[2];
    return inside(t, o[0] + t * d[0]);
  }
  // A cylinder of this radius whose axis stands in front of the middle.
  const r = w / (TAU * place.curve);
  const [qx, qz] = [o[0], o[2] - r];
  const a = d[0] * d[0] + d[2] * d[2];
  const b = qx * d[0] + qz * d[2];
  const disc = b * b - a * (qx * qx + qz * qz - r * r);
  if (a < 1e-9 || disc < 0) return null;
  for (const sign of [-1, 1]) {
    const t = (-b + sign * Math.sqrt(disc)) / a;
    const [x, z] = [o[0] + t * d[0], o[2] + t * d[2]];
    const met = inside(t, Math.atan2(x, r - z) * r);
    if (met) return met;
  }
  return null;
}
export function dot(a: Point, b: Point): number {
  return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}
export function cross(a: Point, b: Point): Point {
  return [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ];
}
export function wrap(a: number): number {
  const turned = (a + PI) % TAU;
  return (turned < 0 ? turned + TAU : turned) - PI;
}
export function clamp(v: number, low: number, high: number): number {
  return Math.min(Math.max(v, low), high);
}
export function toRadians(degrees: number): number {
  return (degrees * PI) / 180;
}
/** What an `f32` has of it. It matters where a number is told to the user. */
export const single = Math.fround;
export const sum = (a: number, b: number): number => single(single(a) + single(b));
/** `{:.1}` in Rust, for a single: right between two, the even one. */
export function tenths(v: number): string {
  const [n, half] = [Math.floor(v * 10), (v * 10) % 1 === 0.5];
  return ((half ? n + (n % 2) : Math.round(v * 10)) / 10).toFixed(1);
}
