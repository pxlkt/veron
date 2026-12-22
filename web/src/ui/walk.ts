//! src/environment/world/walk.rs: where one can walk in a room, its floors and
//! what stands on them.
import { type Matrix, type Pair, type Point, Pose, clamp } from "./geom.ts";

/** Two corners, in x and z. */
export type Area = [Pair, Pair];
/** How wide someone who walks is, to either side. */
const GIRTH = 0.18;
/** How high the eyes of someone who stands are. */
export const STANDS = 1.6;
/** Meters a second, how fast that is reached, and how fast it is lost. */
export const SPEED = 1.7;
/** Who runs is so many times as fast. */
export const RUN = 1.9;
/** How fast a jump leaves the floor, and what brings them back to it. */
const LEAP = 3;
const FALL = 9.8;
const STARTS = 6;
const STOPS = 9;
/** How much of the way up or down a step the eyes get in a second. */
const CLIMB = 9;
/** No step up is higher than this, and what is further down than that is fallen
 *  to. */
const STEP = 0.65;
const DROP = 0.45;
/** How far above the water the eyes of whoever fell into it stay. */
const AFLOAT = 0.45;
/** A stick pushed less than this far is at rest. */
const REST = 0.18;
/** Getting out of a seat takes this long. */
const RISE = 0.7;
/** A stride is no longer than this, so that nobody steps through a wall. */
const STRIDE = 0.05;

/** Somewhere to stand. */
export interface Floor {
  area: Area;
  height: number;
  /** The middle and the radius of a circle that ends it as well. */
  round: [Pair, number] | null;
}
export interface Ground {
  /** Each lies over those before it. */
  floors: Floor[];
  /** What is in the way. */
  walls: Area[];
  /** How high the water is that whoever walks off the floors falls into.
   *  Without it the first floor goes on for ever. */
  water: number | null;
}
const holds = ({ area: [a, b], round }: Floor, [x, z]: Pair): boolean =>
  a[0] <= x &&
  x <= b[0] &&
  a[1] <= z &&
  z <= b[1] &&
  (!round || Math.hypot(x - round[0][0], z - round[0][1]) <= round[1]);
/** The floor there, or the first one's height over water. */
export const floorAt = (ground: Ground, at: Pair): number => under(ground, at) ?? ground.floors[0]!.height;
/** The floor there, unless there is only water. */
export function under({ floors, water }: Ground, at: Pair): number | null {
  const floor = floors.findLast((f) => holds(f, at));
  return floor?.height ?? (water === null ? floors[0]!.height : null);
}
/** Where someone gets to who goes from one place toward another a little way
 *  off, and is so high above the floor. */
function stride(ground: Ground, from: Pair, toward: Pair, lift: number): Pair | null {
  const to = clear(ground, toward);
  const floor = under(ground, from);
  if (!to || floor === null) return to;
  const most = floor + STEP + lift;
  // Who has come down right beside what is too high gets away from it.
  const fits =
    (under(ground, to) ?? most) <= most && (roomy(ground, to, most) || !roomy(ground, from, most));
  return fits ? to : null;
}
/** Whether nothing right beside them is higher than that. */
function roomy(ground: Ground, [x, z]: Pair, most: number): boolean {
  for (let i = 0; i < 8; i++) {
    const turn = (i * Math.PI) / 4;
    const beside: Pair = [x + GIRTH * Math.sin(turn), z + GIRTH * Math.cos(turn)];
    if ((under(ground, beside) ?? most) > most) return false;
  }
  return true;
}
/** The nearest place to `at` that is clear of what stands near it, if there is
 *  one a few steps away. */
function clear({ walls }: Ground, at: Pair): Pair | null {
  for (let i = 0; i < 12; i++) {
    const was = at;
    for (const wall of walls) at = out(at, wall);
    if (Math.abs(at[0] - was[0]) + Math.abs(at[1] - was[1]) < 1e-5) return at;
  }
  return null;
}
/** Where whoever sits at `[x, z]` stands up, facing `ahead`: near, and before
 *  the seat rather than behind it. */
function beside(ground: Ground, [x, z]: Pair, ahead: Pair): Pair {
  let [best, nearest]: [Pair, number] = [[x, z], Infinity];
  for (let ring = 0; ring < 40; ring++) {
    const r = ring * 0.1;
    for (let turn = 0; turn < 16; turn++) {
      const [s, c] = [Math.sin((turn * Math.PI) / 8), Math.cos((turn * Math.PI) / 8)];
      const far = r * (1.5 - 0.5 * (s * ahead[0] + c * ahead[1]));
      // Rounding, which Rust has another of, decides neither which of two is
      // nearer nor whether one touches a wall.
      if (far > nearest - 1e-4) continue;
      const at: Pair = [x + r * s, z + r * c];
      const to = under(ground, at) === null ? null : clear(ground, at);
      if (to && Math.hypot(to[0] - at[0], to[1] - at[1]) < 1e-4) [best, nearest] = [at, far];
    }
  }
  return best;
}
/** `at`, moved out of a wall by the shortest way. */
function out([x, z]: Pair, [a, b]: Area): Pair {
  const near: Pair = [clamp(x, a[0], b[0]), clamp(z, a[1], b[1])];
  const [dx, dz] = [x - near[0], z - near[1]];
  const far = Math.hypot(dx, dz);
  if (far >= GIRTH) return [x, z];
  if (far > 1e-6) {
    const k = GIRTH / far;
    return [near[0] + dx * k, near[1] + dz * k];
  }
  const ways = [x - a[0], b[0] - x, z - a[1], b[1] - z];
  const i = ways.indexOf(Math.min(...ways));
  if (i === 0) return [a[0] - GIRTH, z];
  if (i === 1) return [b[0] + GIRTH, z];
  return i === 2 ? [x, a[1] - GIRTH] : [x, b[1] + GIRTH];
}

/** Someone who has got up, in the room's own frame. */
export class Walk {
  private velocity: Pair = [0, 0];
  /** Where they stand up to, and how long since they began. */
  private to: Pair;
  private up = 0;
  /** How high they have jumped, and how fast they rise. */
  private lift = 0;
  private rises = 0;
  /** For how many seconds they have been falling, or lain in the water. */
  fell: number | null = null;
  /** Where their eyes are, and where they were while they sat. */
  private constructor(
    ground: Ground,
    public at: Point,
    private from: Point,
    seat: Pair,
    ahead: Pair,
    /** How high those are as they stand. */
    private tall: number,
  ) {
    this.to = beside(ground, seat, ahead);
  }
  /** Out of a seat, where one looks along `seat`, by someone whose eyes are at
   *  `from` and `tall` above the floor as they stand. */
  static begin(ground: Ground, seat: Matrix, from: Point, tall: number): Walk {
    const [eye, back] = [Pose(seat).origin(), Pose(seat).axis(2)];
    return new Walk(ground, from, from, [eye[0], eye[2]], [-back[0], -back[2]], tall);
  }
  /** The same, once they stand. */
  static beside(ground: Ground, seat: Matrix, tall: number): Walk {
    const walk = Walk.begin(ground, seat, Pose(seat).origin(), tall);
    walk.update(ground, [0, 0], [0, 0], RISE);
    return walk;
  }
  /** They are someone else now, whose eyes are this high. */
  grow(tall: number): void {
    const [x, y, z] = this.at;
    this.at = [x, y + tall - this.tall, z];
    this.tall = tall;
  }
  /** Off the floor, if they are on it. */
  jump(): void {
    if (this.up >= RISE && !this.jumps()) this.rises = LEAP;
  }
  /** Whether they are in the air. */
  jumps(): boolean {
    return this.lift > 0 || this.rises > 0 || this.fell !== null;
  }
  /** How far they are up, from 0 to 1. */
  risen(): number {
    const t = Math.min(this.up / RISE, 1);
    return t * t * (3 - 2 * t);
  }
  speed(): number {
    return Math.hypot(...this.velocity);
  }
  /** `push` is where to and how fast, 1 being a walk, in the room's frame.
   *  Their head is really `aside` from `at`, as they lean and step about, and that is what
   *  walls stop. */
  update(ground: Ground, push: Pair, aside: Pair, dt: number): void {
    if (this.up < RISE) {
      // Rounding, which Rust has another of, takes no frame more.
      this.up += dt + 1e-6;
      const k = this.risen();
      const to = [this.to[0], floorAt(ground, this.to) + this.tall, this.to[1]];
      this.at = this.from.map((v, i) => v + (to[i]! - v) * k) as Point;
      return;
    }
    if (this.fell !== null && ground.water !== null) {
      this.fell += dt;
      this.rises -= FALL * dt;
      // The water catches them softly.
      const left = ground.water + AFLOAT - this.at[1];
      const falls = Math.max(this.rises * dt, left * (1 - Math.exp(-CLIMB * dt)));
      const k = Math.exp((-STOPS / 3) * dt);
      const [a, b] = (this.velocity = this.velocity.map((v) => v * k) as Pair);
      const [x, y, z] = this.at;
      const to = clear(ground, [x + a * dt, z + b * dt]) ?? [x, z];
      this.at = [to[0], y + falls, to[1]];
      return;
    }
    const wants = push.map((v) => v * SPEED) as Pair;
    const by: Pair = [wants[0] - this.velocity[0], wants[1] - this.velocity[1]];
    const far = Math.hypot(...by);
    const faster = Math.hypot(...wants) >= this.speed();
    const most = (faster ? STARTS : STOPS) * dt;
    const k = far > most ? most / far : 1;
    this.velocity = this.velocity.map((v, i) => v + by[i]! * k) as Pair;
    const speed = this.speed();
    const steps = Math.max(Math.ceil((speed * dt) / STRIDE), 1);
    const was: Pair = [this.at[0] + aside[0], this.at[2] + aside[1]];
    let at = was;
    for (let i = 0; i < steps; i++) {
      // Nobody is pushed about who only leans over something.
      if (speed === 0) break;
      const [a, b] = this.velocity.map((v) => (v * dt) / steps) as Pair;
      const go = (x: number, z: number) => stride(ground, at, [at[0] + x, at[1] + z], this.lift);
      // What is too high to step on is walked along as well.
      const to = go(a, b) ?? go(a, 0) ?? go(0, b);
      if (!to) break;
      at = to;
      if (under(ground, at) === null) {
        this.fell = 0;
        break;
      }
    }
    // What stops them stops them: they do not run on against it. Nor are they
    // any faster for having been moved out of it.
    if (dt > 0) {
      const went = at.map((v, i) => (v - was[i]!) / dt) as Pair;
      const k = Math.min(speed / Math.max(Math.hypot(...went), 1e-6), 1);
      this.velocity = went.map((v) => v * k) as Pair;
    }
    if (this.fell !== null) {
      this.at = [at[0] - aside[0], this.at[1], at[1] - aside[1]];
      return;
    }
    const eyes = floorAt(ground, at) + this.tall;
    let low = this.at[1] - this.lift;
    if (low - eyes > DROP) {
      this.lift += low - eyes;
      low = eyes;
    }
    this.lift += this.rises * dt - (FALL * dt * dt) / 2;
    this.rises -= FALL * dt;
    if (this.lift <= 0) this.lift = this.rises = 0;
    const y = low + (eyes - low) * (1 - Math.exp(-CLIMB * dt)) + this.lift;
    this.at = [at[0] - aside[0], y, at[1] - aside[1]];
  }
}
/** Whether a stick is pushed at all. */
export const pushed = (stick: Pair): boolean => Math.hypot(...stick) > REST;
/** Where a stick or keys push someone who looks from `head`, in the frame that
 *  is in. `[x, y]` is right and forward. It is as much as nothing near rest. */
export function push([x, y]: Pair, head: Matrix): Pair {
  const far = Math.hypot(x, y);
  if (far <= REST) return [0, 0];
  const much = Math.min((far - REST) / (1 - REST), 1) / far;
  // Of one who looks straight up or down, the top of the head says where.
  const [back, up] = [Pose(head).axis(2), Pose(head).axis(1)];
  const ahead: Pair = [up[0] * back[1] - back[0], up[2] * back[1] - back[2]];
  const long = Math.max(Math.hypot(...ahead), 1e-6);
  const [ax, az] = ahead.map((v) => (v / long) * much) as Pair;
  return [ax * y - az * x, az * y + ax * x];
}
