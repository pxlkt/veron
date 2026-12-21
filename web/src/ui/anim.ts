//! src/ui/anim.rs
import { type Matrix, Pose, clamp } from "./geom.ts";

export const QUICK = 0.25;
export const PANEL = 0.5;

export type Ease = "Out" | "Spring" | "InOut";
const BEZIER: Record<Ease, [number, number, number, number]> = {
  Out: [0.2, 0.8, 0.2, 1],
  Spring: [0.2, 0.9, 0.3, 1.12],
  InOut: [0.65, 0, 0.35, 1],
};
/** `Ease::at` in Rust: CSS `cubic-bezier` progress for linear time `p`. */
export function ease(kind: Ease, p: number): number {
  if (p <= 0 || p >= 1) return clamp(p, 0, 1);
  const [x1, y1, x2, y2] = BEZIER[kind];
  const bez = (t: number, a: number, b: number) =>
    3 * (1 - t) ** 2 * t * a + 3 * (1 - t) * t * t * b + t * t * t;
  let [lo, hi] = [0, 1];
  for (let i = 0; i < 14; i++) {
    const t = (lo + hi) * 0.5;
    if (bez(t, x1, x2) < p) lo = t;
    else hi = t;
  }
  return bez((lo + hi) * 0.5, y1, y2);
}
export class Tween {
  private constructor(
    private start: number,
    private from: number,
    private to: number,
    private duration: number,
    private ease: Ease,
  ) {}
  /** A value at rest. */
  static at(value = 0): Tween {
    return new Tween(0, value, value, 0, "Out");
  }
  value(now: number): number {
    if (this.duration <= 0) return this.to;
    const p = (now - this.start) / this.duration;
    if (p >= 1) return this.to;
    return this.from + (this.to - this.from) * ease(this.ease, p);
  }
  /** Head for `to` from wherever the value is now. A repeated target keeps
   *  the motion already under way. */
  set(now: number, to: number, duration: number, ease: Ease): void {
    if (to !== this.to) {
      this.from = this.value(now);
      this.start = now;
      this.to = to;
      this.duration = duration;
      this.ease = ease;
    }
  }
  toggle(now: number, on: boolean, duration: number, ease: Ease): void {
    this.set(now, on ? 1 : 0, duration, ease);
  }
  snap(value: number): void {
    Object.assign(this, Tween.at(value));
  }
  target(): number {
    return this.to;
  }
  elapsed(now: number): number {
    return now - this.start;
  }
  settled(now: number): boolean {
    return this.elapsed(now) >= this.duration;
  }
}
/** A pose that eases to where it is sent. */
export class Glide {
  private from: Matrix;
  private to: Matrix;
  private going = Tween.at(1);
  constructor(at: Matrix = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]]) {
    this.from = this.to = at;
  }
  at(now: number): Matrix {
    const t = this.going.value(now);
    return t === 1 ? this.to : Pose(this.from).blend(this.to, t);
  }
  target(): Matrix {
    return this.to;
  }
  snap(to: Matrix): void {
    this.from = this.to = to;
    this.going.snap(1);
  }
  /** Head for `to` from wherever the pose is now. */
  set(now: number, to: Matrix, duration: number, ease: Ease): void {
    if (to.some((row, i) => row.some((v, k) => v !== this.to[i]![k]))) {
      this.from = this.at(now);
      this.to = to;
      this.going.snap(0);
      this.going.set(now, 1, duration, ease);
    }
  }
}
