//! src/environment/world/waves.rs: water that comes in waves, which src/waves.glsl
//! draws. All three have to be the same.
import { type Pair, clamp } from "./geom.ts";
import type { Area } from "./walk.ts";

/** Water between walls, whose still surface is at 0. The shore is toward +z. */
export interface Pool {
  area: Area;
  /** Where the bottom meets the still water, how much it falls for each meter
   *  away from there, and how deep it is at most. */
  shore: number;
  slope: number;
  deep: number;
  /** How high the highest get above still water where it is deep, how many
   *  seconds there are from one to the next, and from the highest of them to the
   *  next such. */
  high: number;
  every: number;
  sets: number;
}
const G = 9.8;
/** Water that never quite runs out at the shore, so that waves get there. */
const FILM = 0.12;
/** The water at one place. */
export interface Sea {
  height: number;
  /** How fast it goes toward the shore. */
  flow: number;
}
/** The water at `[x, z]`, if there is any. `tide` is the time. */
export function seaAt(pool: Pool, [x, z]: Pair, tide: number): Sea | null {
  const [a, b] = pool.area;
  if (x < a[0] || x > b[0] || z < a[1] || z > b[1]) return null;
  const from = pool.shore - z;
  const d = clamp(pool.slope * from, 0, pool.deep) + FILM;
  // How long a wave takes from here to the shore.
  const reach = pool.deep / pool.slope;
  const run = 2 / (pool.slope * Math.sqrt(G));
  const left =
    from < 0
      ? from / Math.sqrt(G * FILM)
      : run * (Math.sqrt(d) - Math.sqrt(FILM)) + Math.max(from - reach, 0) / Math.sqrt(G * d);
  const phase = (2 * Math.PI * (tide + left)) / pool.every;
  const set = 0.55 + 0.45 * Math.cos((2 * Math.PI * (tide + left)) / pool.sets);
  const t = clamp(d - 0.2, 0, 1);
  const steep = 1 - t * t * (3 - 2 * t);
  // It breaks where it is too shallow for it.
  const tall = pool.high * set * Math.sqrt(Math.sqrt((pool.deep + FILM) / d));
  const high = tall / Math.sqrt(1 + (tall / (0.4 * d)) ** 2);
  const across = 1 + 0.25 * Math.cos((3 * Math.PI * (x - a[0])) / (b[0] - a[0]));
  const shape =
    Math.cos(phase) * across +
    0.22 * steep * Math.sin(2 * phase) +
    (0.1 + 0.15 * steep) * Math.cos(2 * phase);
  const height = high * shape;
  return { height, flow: 0.8 * height * Math.sqrt(G / d) };
}
const MESH = 0.16;
/** A flat net over it, for the shader to lift, from its far end on. So a wave is
 *  drawn over those behind it. */
export function net({ area: [a, b] }: Pool): { corners: Float32Array<ArrayBuffer>; indices: Uint32Array<ArrayBuffer> } {
  const [cols, rows] = [0, 1].map((i) => Math.ceil((b[i]! - a[i]!) / MESH)) as Pair;
  const at = (i: 0 | 1, k: number, n: number) => a[i] + ((b[i] - a[i]) * k) / n;
  const corners = new Float32Array((cols + 1) * (rows + 1) * 3);
  const indices = new Uint32Array(cols * rows * 6);
  let [c, n] = [0, 0];
  for (let j = 0; j <= rows; j++) {
    for (let i = 0; i <= cols; i++, c += 3) {
      corners.set([at(0, i, cols), 0, at(1, j, rows)], c);
      if (i === cols || j === rows) continue;
      const [k, below] = [c / 3, cols + 1];
      indices.set([k, k + 1, k + below, k + below, k + 1, k + below + 1], n);
      n += 6;
    }
  }
  return { corners, indices };
}
/** The time that waves go by, which is the same for everyone. It starts again
 *  each hour, which is as long as many whole sets are. */
export const tide = (): number => (Date.now() % 3_600_000) / 1000;
