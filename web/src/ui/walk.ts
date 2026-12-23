//! src/environment/world/walk.rs: where one can walk in a room, its floors and
//! what stands on them.
import { type Matrix, type Pair, type Point, Pose, clamp, cross } from "./geom.ts";
import { type Pool, type Sea, seaAt } from "./waves.ts";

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
/** And those of whoever swims, whom waves lift. */
const SWIMS = 0.2;
/** Water carries all of someone who floats, none of whoever is this far above where
 *  they float, and more the deeper they go. It also slows them down, which is how
 *  soon they are done bobbing. */
const GIVES = 0.35;
const DRAGS = 5;
/** A wave does not throw anyone faster than this. */
const HEAVES = 2.5;
/** Whoever comes down deep keeps their eyes this far above the water. */
const GASPS = 0.08;
/** Knees that a floor under water bends push back by so much for each meter, and
 *  stop as soon. */
const KNEES = 160;
const BENDS = 20;
/** Kicking gets whoever floats up as fast as this. */
const KICKS = 1.9;
/** Who is up to here in water, as a share of how tall they are, is slowed down by
 *  this much of their speed, and carried along by it by this much. */
const CHEST = 0.75;
const WADES = 0.55;
const CARRIED = 0.75;
/** A stick pushed less than this far is at rest. */
const REST = 0.18;
/** Getting out of a seat takes this long. */
const RISE = 0.7;
/** A stride is no longer than this, so that nobody steps through a wall. */
const STRIDE = 0.05;

/** What a floor is, for whoever hears steps on it, in the order that
 *  assets/ambience/steps.ogg has them. */
const TREADS = ["Wood", "Boards", "Carpet", "Tile"] as const;
/** Somewhere to stand. */
export interface Floor {
  area: Area;
  /** How high it is where z is least, and how much it rises for each meter from
   *  there. */
  height: number;
  slope: number;
  /** The middle and the radius of a circle that ends it as well. */
  round: [Pair, number] | null;
  tread: (typeof TREADS)[number];
}
export interface Ground {
  /** Each lies over those before it. */
  floors: Floor[];
  /** What is in the way. */
  walls: Area[];
  /** How high the water is that whoever walks off the floors falls into.
   *  Without it the first floor goes on for ever. */
  water: number | null;
  /** Water that has a floor, to wade and swim in. */
  pool: Pool | null;
}
const heightAt = ({ area, height, slope }: Floor, [, z]: Pair): number => height + slope * (z - area[0][1]);
const holds = ({ area: [a, b], round }: Floor, [x, z]: Pair): boolean =>
  a[0] <= x &&
  x <= b[0] &&
  a[1] <= z &&
  z <= b[1] &&
  (!round || Math.hypot(x - round[0][0], z - round[0][1]) <= round[1]);
/** The floor there, or the first one's height over water. */
export const floorAt = (ground: Ground, at: Pair): number => under(ground, at) ?? heightAt(ground.floors[0]!, at);
/** The floor there, unless there is only water. */
export function under({ floors, water }: Ground, at: Pair): number | null {
  const floor = floors.findLast((f) => holds(f, at));
  if (floor) return heightAt(floor, at);
  return water === null ? heightAt(floors[0]!, at) : null;
}
/** What the floor there is, by its place in TREADS. */
export const treadAt = ({ floors }: Ground, at: Pair): number =>
  TREADS.indexOf((floors.findLast((f) => holds(f, at)) ?? floors[0]!).tread);
/** The water of the pool there, if it is over the floor. */
export function sea(ground: Ground, at: Pair, tide: number): Sea | null {
  const there = ground.pool && seaAt(ground.pool, at, tide);
  return there && there.height > floorAt(ground, at) ? there : null;
}
/** Where a ring is that someone has round their waist whose eyes are there, and
 *  with their waist this far below. The higher the water gets there, the more the ring
 *  lies as that does. */
export function worn(ground: Ground, [x, y, z]: Point, below: number, tide: number): Matrix {
  const APART = 0.3;
  const NEAR = 0.3;
  const waist = y - below;
  const over = (x: number, z: number) => sea(ground, [x, z], tide)?.height ?? null;
  const there = over(x, z);
  const on = there === null ? 0 : ease((there - waist) / NEAR + 1);
  const rise = (a: number | null, b: number | null) =>
    a !== null && b !== null ? (on * (b - a)) / (2 * APART) : 0;
  const dx = rise(over(x - APART, z), over(x + APART, z));
  const dz = rise(over(x, z - APART), over(x, z + APART));
  const unit = (v: Point) => v.map((k) => k / Math.hypot(...v)) as Point;
  const [up, right] = [unit([-dx, 1, -dz]), unit([1, dx, 0])];
  const back = cross(right, up);
  const at = [x, waist, z];
  return [0, 1, 2].map((i) => [right[i], up[i], back[i], at[i]]) as Matrix;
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
/** From 0 to 1, slowly at both ends. */
export function ease(k: number): number {
  const t = clamp(k, 0, 1);
  return t * t * (3 - 2 * t);
}
/** How much someone's legs hang whose eyes are this far above where they would be if
 *  they stood, from 0 to 1, and how much further up their feet are than that. */
export function hangs(over: number): [air: number, up: number] {
  const TUCK = 0.08;
  const air = ease(over / 0.25);
  return [air, Math.max(over, 0) + TUCK * air];
}
/** Where the eyes of someone as tall as people are would be, for the feet of whoever
 *  is `small` to be where they are. Their own are at `y`, and the floor, if there is one,
 *  is this far below 0. */
export function human(y: number, floor: number | null, small: number, jumps: boolean): number {
  const over = floor === null ? 1 : y + floor - STANDS * small;
  if (floor !== null && (!jumps || over <= 0)) return (y + floor) / small - floor;
  const tucked = hangs(over)[1] - over;
  return y + (STANDS - tucked) * (1 - small);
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
  /** The time that waves go by, and how far above them the eyes stay of whoever
   *  has something on that floats. */
  tide = 0;
  buoy: number | null = null;
  /** What waves do not know of: how much higher the water is where they are for what
   *  everyone does in it. */
  stir = 0;
  /** The water has lifted them off its floor. How fast they rise in it, and where
   *  it had them float just now. */
  floats = false;
  private heaves = 0;
  private level: number | null = null;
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
  /** Off the floor, if they are on it. Who floats kicks. */
  jump(): void {
    if (this.level !== null && Math.abs(this.at[1] - this.level) < 0.15) this.heaves = Math.max(this.heaves, KICKS);
    else if (this.up >= RISE && !this.jumps() && !this.floats) this.rises = LEAP;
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
    const was: Pair = [this.at[0] + aside[0], this.at[2] + aside[1]];
    const water = sea(ground, was, this.tide);
    const deep = water ? water.height - floorAt(ground, was) : 0;
    const into = Math.min(deep / (CHEST * this.tall), 1);
    const wants = push.map((v) => v * SPEED * (1 - WADES * into)) as Pair;
    const by: Pair = [wants[0] - this.velocity[0], wants[1] - this.velocity[1]];
    const far = Math.hypot(...by);
    const faster = Math.hypot(...wants) >= this.speed();
    const most = (faster ? STARTS : STOPS) * dt;
    const k = far > most ? most / far : 1;
    this.velocity = this.velocity.map((v, i) => v + by[i]! * k) as Pair;
    const speed = this.speed();
    const steps = Math.max(Math.ceil((speed * dt) / STRIDE), 1);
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
    // The water takes them along, forth and back, as far as walls let it.
    if (water) {
      const by = water.flow * CARRIED * into * into * dt;
      at = stride(ground, at, [at[0], at[1] + by], this.lift) ?? at;
    }
    const stands = floorAt(ground, at) + this.tall;
    const above = sea(ground, at, this.tide);
    const buoy = ((this.buoy ?? SWIMS) * this.tall) / STANDS;
    const lifted = above ? above.height + this.stir + buoy : stands;
    // Whom a wave sets down is not done with it before their legs have them.
    const lands =
      above !== null && this.floats && (Math.abs(this.heaves) > 0.05 || Math.abs(this.at[1] - stands) > 0.01);
    const there = (y: number): Point => [at[0] - aside[0], y, at[1] - aside[1]];
    if (lifted > stands || lands) {
      if (!this.floats) this.heaves = this.rises;
      this.heave(lifted, stands, dt);
      const y = Math.max(this.at[1], lifted - buoy + GASPS);
      if (y > this.at[1]) this.heaves = Math.max(this.heaves, 0);
      this.lift = this.rises = 0;
      this.floats = true;
      this.at = there(y);
      return;
    }
    this.floats = false;
    this.level = null;
    const eyes = stands;
    let low = this.at[1] - this.lift;
    if (low - eyes > DROP) {
      this.lift += low - eyes;
      low = eyes;
    }
    this.lift += this.rises * dt - (FALL * dt * dt) / 2;
    this.rises -= FALL * dt;
    if (this.lift <= 0) this.lift = this.rises = 0;
    const y = low + (eyes - low) * (1 - Math.exp(-CLIMB * dt)) + this.lift;
    this.at = there(y);
  }
  /** Up and down in water that has them float at `lifted`: they have weight, so they
   *  fall into it, go under and come up again. Where they stand is as low as their
   *  knees let them. */
  private heave(lifted: number, stands: number, since: number): void {
    if (since <= 0) return;
    const from = this.level ?? lifted;
    this.level = lifted;
    const rate = clamp((lifted - from) / since, -HEAVES, HEAVES);
    const steps = Math.max(Math.ceil(since * 90), 1);
    const dt = since / steps;
    let y = this.at[1];
    for (let i = 1; i <= steps; i++) {
      const level = from + ((lifted - from) * i) / steps;
      const holds = clamp(1 + (level - y) / GIVES, 0, 2.5);
      const drag = DRAGS * Math.min(holds, 1) * dt;
      const bent = stands - y;
      // Legs that stand carry what the water does not.
      const up = FALL * Math.max(holds - 1, bent > 0 ? 0 : -1);
      this.heaves = (this.heaves + up * dt + drag * rate) / (1 + drag);
      if (bent > 0) this.heaves = (this.heaves + KNEES * bent * dt) / (1 + BENDS * dt);
      y += this.heaves * dt;
    }
    this.at = [this.at[0], y, this.at[2]];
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
