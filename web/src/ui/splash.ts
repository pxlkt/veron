//! src/environment/world/splash.rs: how whoever is in a pool stirs its water, over
//! what its waves do. Nobody sends any of it: everyone sees where the others are,
//! and works it out from that.
import { type Pair, type Point, clamp } from "./geom.ts";
import { type Ground, floorAt, sea } from "./walk.ts";
import type { Pool } from "./waves.ts";

/** Meters from one cell to the next. splash.glsl has it too, and the rest that says
 *  what is where in the picture. */
const CELL = 0.125;
/** Rows of the picture below the cells, for drops, each of which takes three pixels. */
const DROP_ROWS = 8;
const DROP_WIDE = 3;
const DROPS = 320;
/** Heights go this far up and down, and slopes too, in a byte. */
const HIGHEST = 0.32;
const STEEPEST = 1.2;
/** The box that drops are within over the pool, and how fast and how large they are
 *  at most. */
const LOWEST = -1;
const TALLEST = 4;
const FASTEST = 8;
const LARGEST = 0.05;
/** It goes on in steps of the same length however many frames there are, and of what
 *  took longer than so many the rest is left out. */
const STEP = 1 / 60;
const MOST_STEPS = 4;
/** How fast rings go, and what is left after a second of how fast the water rises
 *  and of how high it is. */
const RINGS = 1.75;
const TIRES = 0.75;
const SETTLES = 0.9;
/** How much of what is pushed aside rises beside it, and how deep a hole whoever hits
 *  the water makes, for each meter a second. What was in it is round it. */
const SHOVES = 0.3;
const DENTS = 0.2;
/** Water moved this fast is white, and how soon that is gone. */
const WHITE = 0.45;
const CLEARS = 1.1;
/** Whoever hits the water faster than this throws drops, and this many for each
 *  meter a second and each meter round them. */
const HARD = 0.9;
const THROWS = 75;
/** What is only this much faster than that is not heard. */
const HEARD = 0.15;
const FALL = 9.8;
/** Nothing moves any more. */
const STILL = 0.002;

/** Something in the water, as a post that stands from `at` up. */
export interface Dip {
  /** Whose it is, and which part of them. */
  id: number;
  at: Point;
  wide: number;
  high: number;
}
interface Was {
  dip: Dip;
  /** How much of it was under water. */
  deep: number;
  /** It may throw drops again at this time, and be heard to only go along at that. */
  rests: number;
  quiet: number;
}
interface Drop {
  at: Point;
  goes: Point;
  size: number;
  /** How long it has been there. */
  age: number;
}
/** Something hit the water: where and how hard, from 0 to 1. */
export interface Hit {
  at: Point;
  hard: number;
}
/** To the nearest: what is all but still is still. */
const byte = (v: number) => ((v < -1 ? -1 : v > 1 ? 1 : v) * 127 + 128.5) | 0;

export class Splash {
  private readonly size: Pair;
  private readonly from: Pair;
  /** How high each cell is over the waves, how fast it rises, and how white it is. */
  private readonly high: Float32Array;
  private readonly rises: Float32Array;
  private readonly white: Float32Array;
  /** For each row, how much a cell is pulled by those beside it. */
  private readonly pulls: Float32Array;
  private readonly pixels: Uint8Array<ArrayBuffer>;
  private readonly drops: Drop[] = [];
  private was: Was[] = [];
  private left = 0;
  private time = 0;
  private seed = 1;
  /** Whether anything moves. */
  private moves = false;
  /** Goes up whenever the picture is another. */
  revision = 0;
  /** What there is to hear since it was last asked. */
  hits: Hit[] = [];

  constructor(pool: Pool) {
    const [a, b] = pool.area;
    const [wide, long] = [0, 1].map((i) => Math.round((b[i]! - a[i]!) / CELL) | 0) as Pair;
    this.size = [wide, long];
    this.from = a;
    this.pulls = Float32Array.from({ length: long }, (_, j) => {
      const z = a[1] + (j + 0.5) * CELL;
      const deep = clamp(pool.slope * (pool.shore - z), 0, pool.deep);
      // Slower where it is shallow, and none gets up the dry beach.
      return Math.min(FALL * deep, RINGS * RINGS) / (CELL * CELL);
    });
    this.high = new Float32Array(wide * long);
    this.rises = new Float32Array(wide * long);
    this.white = new Float32Array(wide * long);
    this.pixels = new Uint8Array(wide * (long + DROP_ROWS) * 4);
  }
  /** From 0 to 1, the same ones as in Rust. */
  private chance(): number {
    let s = this.seed;
    s ^= s << 13;
    s ^= s >>> 17;
    s ^= s << 5;
    this.seed = s >>> 0;
    return (this.seed >>> 8) / (1 << 24);
  }
  /** How much higher the water is at `[x, z]` than its waves have it. */
  at([x, z]: Pair): number {
    const wide = this.size[0];
    const long = this.size[1];
    let [u, v] = [(x - this.from[0]) / CELL - 0.5, (z - this.from[1]) / CELL - 0.5];
    if (!this.moves || u < -0.5 || v < -0.5 || u > wide || v > long) return 0;
    [u, v] = [clamp(u, 0, wide - 1.001), clamp(v, 0, long - 1.001)];
    const [i, j] = [Math.floor(u), Math.floor(v)];
    const [s, t] = [u - i, v - j];
    const h = (i: number, j: number) => this.high[j * wide + i]!;
    return (
      (h(i, j) * (1 - s) + h(i + 1, j) * s) * (1 - t) + (h(i, j + 1) * (1 - s) + h(i + 1, j + 1) * s) * t
    );
  }
  /** The cells round there, by how much each has of something `wide`. */
  private round(x: number, z: number, wide: number, each: (cell: number, much: number) => void): void {
    wide = Math.max(wide, CELL);
    const reach = (2 * wide) / CELL;
    const [across, long] = this.size;
    const [u, v] = [(x - this.from[0]) / CELL, (z - this.from[1]) / CELL];
    const last = Math.min(Math.ceil(v + reach), long);
    const end = Math.min(Math.ceil(u + reach), across);
    for (let j = Math.max(Math.floor(v - reach), 0); j < last; j++) {
      for (let i = Math.max(Math.floor(u - reach), 0); i < end; i++) {
        const [dx, dz] = [(i + 0.5 - u) * CELL, (j + 0.5 - v) * CELL];
        each(j * across + i, Math.exp(-(dx * dx + dz * dz) / (wide * wide)));
      }
    }
    this.moves = true;
  }
  /** Push as much water up round there as something takes of its place. */
  private shove(x: number, z: number, wide: number, much: number): void {
    if (much === 0) return;
    const { high } = this;
    this.round(x, z, wide, (i, k) => {
      high[i] = clamp(high[i]! + much * k, -0.3, 0.3);
    });
  }
  private dent(x: number, z: number, wide: number, deep: number): void {
    const { high } = this;
    this.round(x, z, wide, (i, k) => {
      // `k` is e to the power of this.
      const far = -Math.log(k);
      high[i] = clamp(high[i]! + deep * (far - 1) * k, -0.3, 0.3);
    });
  }
  private foam(x: number, z: number, wide: number, much: number): void {
    const { white } = this;
    this.round(x, z, wide, (i, k) => {
      white[i] = Math.min(white[i]! + much * k, 1.2);
    });
  }
  /** Go on for `since` seconds, with all that is in the water now. `tide` is the time
   *  that its waves go by. */
  update(ground: Ground, tide: number, dips: Dip[], since: number): void {
    if (!ground.pool || since <= 0) return;
    since = Math.min(since, 0.1);
    this.time += since;
    this.stir(ground, tide, dips, since);
    if (!this.moves) return;
    this.left += since;
    // Rounding, which Rust has another of, takes no step more or less.
    const steps = Math.min(Math.floor(this.left / STEP + 1e-3), MOST_STEPS);
    this.left = Math.min(this.left - steps * STEP, STEP);
    for (let i = 0; i < steps; i++) this.spread();
    this.fly(ground, tide, since);
    this.revision++;
    const under = (all: Float32Array, most: number) => all.every((v) => Math.abs(v) < most);
    if (!this.drops.length && under(this.high, STILL) && under(this.rises, 5 * STILL) && under(this.white, 0.02)) {
      for (const all of [this.high, this.rises, this.white]) all.fill(0);
      this.moves = false;
    }
  }
  private stir(ground: Ground, tide: number, dips: Dip[], since: number): void {
    this.was = dips.map((dip) => {
      const [x, y, z] = dip.at;
      const level = sea(ground, [x, z], tide)?.height ?? null;
      const deep = level === null ? 0 : clamp(level - y, 0, dip.high);
      const before = this.was.find((w) => w.dip.id === dip.id);
      const next: Was = { dip, deep, rests: before?.rests ?? 0, quiet: before?.quiet ?? 0 };
      if (!before) return next;
      const [a, b, c] = before.dip.at;
      const [dx, dy, dz] = [(x - a) / since, (y - b) / since, (z - c) / since];
      // Who is somewhere else all of a sudden did not go there.
      if (Math.hypot(dx, dy, dz) >= 12) return next;
      this.shove(a, c, dip.wide, -Math.min(before.deep, 0.6) * SHOVES);
      this.shove(x, z, dip.wide, Math.min(deep, 0.6) * SHOVES);
      // How fast it goes in, or along just below the surface.
      const within = deep > 0 && before.deep < Math.min(dip.high, 0.5);
      const sinks = (deep - before.deep) / since;
      const skims = deep > 0 && deep < 0.9 * dip.high ? Math.hypot(dx, dz) * 0.8 : 0;
      const hard = Math.max(sinks, skims, -0.6 * sinks) - HARD;
      if ((within || (sinks < 0 && deep < 0.4)) && hard > 0 && this.time + 1e-3 >= next.rests) {
        const there: Point = [x, level ?? y, z];
        this.throw(there, [dx, dz], dip.wide, hard);
        next.rests = this.time + 0.12;
        // A wake is one long sound, not many.
        const falls = Math.abs(sinks) > skims;
        if (hard > HEARD && (falls || this.time >= next.quiet)) {
          this.hit(there, dip.wide, hard);
          next.quiet = this.time + 0.7;
        }
      }
      return next;
    });
  }
  private hit(at: Point, wide: number, hard: number): void {
    const much = (Math.min(hard, 4) * clamp(wide, 0.08, 0.5)) / 0.5;
    if (this.hits.length < 8) this.hits.push({ at, hard: clamp(much, 0.05, 1) });
  }
  /** Drops and white water. */
  private throw(at: Point, along: Pair, wide: number, hard: number): void {
    hard = Math.min(hard, 4);
    const count = Math.floor(THROWS * hard * Math.sqrt(Math.max(wide, 0.1)));
    for (let i = Math.min(count, DROPS - this.drops.length); i > 0; i--) {
      const turn = 2 * Math.PI * this.chance();
      const [s, c] = [Math.sin(turn), Math.cos(turn)];
      const [a, b, k] = [this.chance(), this.chance(), this.chance()];
      // A crown: what goes up highest goes out least.
      const out = (0.3 + 0.7 * a) * (0.5 + 0.42 * hard) * (1.2 - 0.7 * b);
      const up = (0.8 + 1.0 * hard) * (0.3 + 0.7 * b);
      const from = wide * (0.8 + 0.3 * k);
      this.drops.push({
        at: [at[0] + s * from, at[1] + 0.01, at[2] + c * from],
        goes: [clamp(s * out + 0.45 * along[0], -5, 5), Math.min(up, 5), clamp(c * out + 0.45 * along[1], -5, 5)],
        // Most are small.
        size: 0.007 + 0.026 * k * k * k,
        age: 0,
      });
    }
    const deep = DENTS * Math.min(hard, 3) * Math.sqrt(wide / 0.42);
    this.dent(at[0], at[2], 1.2 * wide + 0.12, deep);
    this.foam(at[0], at[2], 1.9 * Math.max(wide, 0.1), 0.55 * Math.min(hard, 2));
  }
  /** One step of the layer. Beyond an edge it is as high as beside it, so that rings
   *  come back. */
  private spread(): void {
    const wide = this.size[0];
    const long = this.size[1];
    const { high, rises, white } = this;
    const [tires, settles, clears] = [TIRES ** STEP, SETTLES ** STEP, Math.exp(-STEP / CLEARS)];
    for (let j = 0; j < long; j++) {
      const pulls = this.pulls[j]! * STEP;
      const row = j * wide;
      if (pulls <= 0) {
        rises.fill(0, row, row + wide);
        continue;
      }
      const up = j > 0 ? -wide : 0;
      const down = j + 1 < long ? wide : 0;
      for (let i = 0; i < wide; i++) {
        const k = row + i;
        const left = high[i > 0 ? k - 1 : k]!;
        const right = high[i + 1 < wide ? k + 1 : k]!;
        const bends = left + right + high[k + up]! + high[k + down]! - 4 * high[k]!;
        rises[k] = (rises[k]! + pulls * bends) * tires;
      }
    }
    for (let j = 0; j < long; j++) {
      // The beach takes what gets there.
      const keeps = this.pulls[j]! > 0 ? settles : 0.8;
      for (let k = j * wide; k < (j + 1) * wide; k++) {
        const rise = rises[k]!;
        high[k] = (high[k]! + rise * STEP) * keeps;
        const fast = (rise < 0 ? -rise : rise) - WHITE;
        const pale = white[k]! * clears + (fast > 0 ? 1.5 * fast * STEP : 0);
        white[k] = pale < 1.2 ? pale : 1.2;
      }
    }
  }
  private fly(ground: Ground, tide: number, since: number): void {
    const { drops } = this;
    const landed: Drop[] = [];
    const [a, b] = ground.pool!.area;
    const slows = Math.exp(-0.35 * since);
    let kept = 0;
    for (const d of drops) {
      d.age += since;
      d.goes[1] -= FALL * since;
      for (let i = 0; i < 3; i++) {
        d.goes[i]! *= slows;
        d.at[i]! += d.goes[i]! * since;
      }
      const [x, y, z] = d.at;
      if (x < a[0] || x > b[0] || z < a[1] || z > b[1] || d.age > 3) continue;
      if (d.goes[1] <= 0) {
        const level = sea(ground, [x, z], tide)?.height ?? null;
        if (level !== null && y <= level) landed.push(d);
        if (y <= (level ?? floorAt(ground, [x, z]))) continue;
      }
      drops[kept++] = d;
    }
    drops.length = kept;
    for (const { at, size } of landed) {
      this.shove(at[0], at[2], CELL, -0.6 * size);
      this.foam(at[0], at[2], CELL, 9 * size);
    }
  }
  /** How large its picture is. */
  pictureSize(): Pair {
    return [this.size[0], this.size[1] + DROP_ROWS];
  }
  count(): number {
    return this.drops.length;
  }
  /** All of it for the GPU: for each cell how high it is, how steep along x and z and
   *  how white, and then the drops. It is the same array every time. */
  picture(): Uint8Array<ArrayBuffer> {
    const wide = this.size[0];
    const long = this.size[1];
    const { high, white, pixels: out } = this;
    const steep = 1 / (2 * CELL * STEEPEST);
    for (let j = 0, k = 0; j < long; j++) {
      const up = j > 0 ? -wide : 0;
      const down = j + 1 < long ? wide : 0;
      for (let i = 0; i < wide; i++, k++) {
        const left = high[i > 0 ? k - 1 : k]!;
        const right = high[i + 1 < wide ? k + 1 : k]!;
        out[k * 4] = byte(high[k]! / HIGHEST);
        out[k * 4 + 1] = byte((right - left) * steep);
        out[k * 4 + 2] = byte((high[k + down]! - high[k + up]!) * steep);
        const pale = white[k]!;
        out[k * 4 + 3] = pale < 1 ? (pale * 255) | 0 : 255;
      }
    }
    out.fill(0, wide * long * 4);
    const across = Math.floor(wide / DROP_WIDE);
    const most = Math.min(this.drops.length, across * DROP_ROWS);
    for (let i = 0; i < most; i++) {
      const { at, goes, size } = this.drops[i]!;
      const to = ((long + Math.floor(i / across)) * wide + (i % across) * DROP_WIDE) * 4;
      const whole = (from: number, v: number) => {
        const all = Math.floor(clamp(v, 0, 1) * 65535);
        out[to + from] = all >> 8;
        out[to + from + 1] = all & 255;
      };
      whole(0, (at[0] - this.from[0]) / (wide * CELL));
      whole(2, (at[2] - this.from[1]) / (long * CELL));
      whole(4, (at[1] - LOWEST) / (TALLEST - LOWEST));
      out[to + 6] = (size / LARGEST) * 255;
      out[to + 7] = 255;
      for (let k = 0; k < 3; k++) out[to + 8 + k] = byte(goes[k]! / FASTEST);
      out[to + 11] = 255;
    }
    return out;
  }
}
/** Someone jumps in at `[x, z]`, and it is so many seconds later: what tests look at,
 *  the same as in Rust. */
export function plunge(ground: Ground, [x, z]: Pair, tide: number, seconds: number): Splash {
  const splash = new Splash(ground.pool!);
  const frames = Math.round(seconds * 60);
  for (let i = -30; i <= frames; i++) {
    const t = i / 60;
    // Down from the edge until the water has them.
    const y = t < 0 ? -3.5 * t : -0.9 * (1 - Math.exp(-4 * t));
    splash.update(ground, tide + t - seconds, [{ id: 0, at: [x, y, z], wide: 0.24, high: 1.6 }], 1 / 60);
  }
  return splash;
}
