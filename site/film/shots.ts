//! What render.ts films: how the camera flies, who is there, and the time of
//! day. Meters and seconds, in each room's own frame, with -z toward the screen.
import type { Matrix, World } from "../../web/src/contract.ts";
import { type Pair, type Point, aimed } from "../../web/src/ui/geom.ts";

/** What is on the screens, in how many pictures a second, from what file. */
export const SOURCES = { spring: 24, supertuxkart: 60 };
/** What something is at a time, one after another. */
export type Keys = [number, number][];
/** Where the camera is at a time and what it looks at, and how much it sees up
 *  and down for each meter ahead. */
type Flight = [t: number, eye: Point, at: Point, view?: number][];
export interface Guest {
  name: string;
  worn: string[];
  /** Their seat, or where they stand, in x and z, and which way they face. */
  seat?: number;
  at?: Pair;
  yaw?: number;
  /** Where they look from there: to the right, and up. */
  look?: [Keys, Keys];
  /** How high they hold up a hand, and how high they jump. */
  waves?: Keys;
  hops?: Keys;
  talks?: Pair[];
}
export interface Shot {
  world: World;
  seconds: number;
  /** What is on the screen, and where in it that begins. */
  on?: keyof typeof SOURCES;
  film: number;
  flight: Flight;
  guests: Guest[];
  /** Whoever sees this holds their controllers, and brings them this close together. */
  knocks?: Keys;
  time: Keys;
  /** The house lights. */
  shade: Keys;
  tags?: Keys;
  /** The part of the room the film is on in. */
  part?: (t: number) => number;
}
const mix = (a: number, b: number, k: number) => a + (b - a) * k;
export function value(keys: Keys, t: number): number {
  const next = keys.findIndex(([at]) => at > t);
  if (next === 0) return keys[0]![1];
  if (next < 0) return keys.at(-1)![1];
  const [[a, x], [b, y]] = [keys[next - 1]!, keys[next]!];
  const k = (t - a) / (b - a);
  return mix(x, y, k * k * (3 - 2 * k));
}
/** Seconds over which the straight lines between the keys are rounded off. */
const ROUNDED = 1.1;
/** The flight goes in straight lines, and this is the mean of where it is round
 *  `t`, so it never starts, stops or turns all at once. */
export function camera({ flight }: Shot, t: number, aspect: number) {
  const sum = Array<number>(7).fill(0);
  let all = 0;
  for (let i = -24; i <= 24; i++) {
    const weight = Math.exp(-((i / 12) ** 2) * 2);
    const at = t + (i / 24) * ROUNDED * 1.6;
    const last = flight.length - 1;
    // Before the first key and after the last it flies on as it did.
    const k = Math.min(Math.max(flight.findIndex(([when]) => when > at), 0) || (at < flight[0]![0] ? 1 : last), last);
    const [a, b] = [flight[k - 1]!, flight[k]!];
    const by = (at - a[0]) / (b[0] - a[0]);
    const [from, to] = [a, b].map(([, eye, look, view = 0.62]) => [...eye, ...look, view]) as [number[], number[]];
    for (let j = 0; j < 7; j++) sum[j]! += mix(from[j]!, to[j]!, by) * weight;
    all += weight;
  }
  const [x, y, z, a, b, c, view] = sum.map((v) => v / all) as [number, number, number, number, number, number, number];
  const [dx, dy, dz] = [a - x, b - y, c - z];
  const pose: Matrix = aimed([x, y, z], Math.atan2(dx, -dz), Math.atan2(dy, Math.hypot(dx, dz)));
  const fov: [number, number, number, number] = [-view * aspect, view * aspect, view, -view];
  return { eye: [x, y, z] as Point, pose, fov };
}

/** Friends are filmed in two rooms, one after the other. */
export const FILMS: Record<string, string[]> = {
  play: ["knock"],
  marquee: ["marquee"],
  penthouse: ["penthouse"],
  stillwater: ["stillwater"],
  friends: ["shore", "deck"],
};
const still = (v: number): Keys => [[0, v]];
const CROWD: [string, string[]][] = [
  ["Pxl", ["pink", "headphones"]],
  ["Juniper", ["mint", "flower"]],
  ["Moss", ["matcha", "beanie"]],
  ["Captain Bo", ["sky", "captain-hat"]],
  ["Vesper", ["midnight", "halo"]],
  ["Dandy", ["yellow", "glasses"]],
  ["Lilo", ["lilac", "bow"]],
  ["Merle", ["blue", "wizard-hat"]],
  ["Peaches", ["peach", "streak"]],
  ["Queenie", ["coral", "crown"]],
];
const guest = (i: number, rest: Partial<Guest>): Guest => ({ name: CROWD[i]![0], worn: CROWD[i]![1], ...rest });

const LAUGHS: Keys = [[0, 0], [0.4, 1]];
export const SHOTS: Record<string, Shot> = {
  // Theater, a room each.
  marquee: {
    world: "Cinema",
    seconds: 11,
    film: 335,
    flight: [
      [0, [-3.9, 3.0, 5.0], [0.5, 0.2, -4]],
      [4, [-1.9, 2.4, 3.2], [0.5, 0.2, -4]],
      [8, [0.2, 1.7, 2.6], [0.3, 0.3, -4.1]],
      [11, [0.9, 1.2, 2.2], [0.1, 0.35, -4.1]],
    ],
    guests: [],
    time: still(0),
    shade: [[0, 1], [3, 1], [7, 0.2]],
  },
  penthouse: {
    world: "Penthouse",
    seconds: 13,
    film: 60,
    flight: [
      [0, [0.9, 0.8, 9.6], [-4.5, 0.3, 6.6]],
      [3, [-0.9, 0.7, 7.4], [-3.6, 0.5, 2]],
      [5.5, [-2, 0.7, 4.6], [-1.4, 0.7, -4]],
      [9, [-0.9, 1.3, 1.9], [0.2, 0.8, -5]],
      [13, [2.8, 1.7, 2.3], [-0.7, 0.6, -4.6]],
    ],
    guests: [],
    time: [[0, 0.95], [5.5, 1], [12, 2]],
    shade: still(1),
    part: (t) => (t < 5.6 ? 1 : 0),
  },
  stillwater: {
    world: "Lake",
    seconds: 13,
    film: 388,
    flight: [
      [0, [17, -2.3, 5], [1, 0.6, -5]],
      [4.5, [8.8, 0.3, 0.8], [-1, 1.2, -9]],
      [8, [4, 1.7, 2.6], [0, 1.8, -14]],
      [13, [0.9, 1.5, 5.6], [0, 2.9, -16]],
    ],
    guests: [],
    time: [[0, 1], [3.5, 1], [12, 2]],
    shade: still(1),
  },
  // Friends stand: a Tworpian that sits goes through what it sits on.
  shore: {
    world: "Lake",
    seconds: 9,
    film: 388,
    flight: [
      [0, [-2.7, 1.05, 1.1], [-0.1, -0.7, -4], 0.72],
      [9, [1.7, 0.95, 1.2], [-0.5, -0.55, -4], 0.72],
    ],
    guests: [
      guest(0, { at: [-0.45, -1.75], yaw: 0.35, look: [[[2, 0], [2.6, 0.5], [5.4, 0.5], [6, 0]], still(0)], talks: [[4.2, 7]] }),
      guest(1, { at: [0.45, -1.8], yaw: -0.3, waves: [[0.8, 0], [1.4, 1], [3.6, 1], [4.2, 0]], talks: [[0.8, 3.6]] }),
      guest(7, { at: [-1.35, -1.45], yaw: 0.5 }),
      guest(6, { at: [1.35, -1.5], yaw: -0.7 }),
    ],
    time: still(1.5),
    shade: still(1),
    tags: still(1),
  },
  deck: {
    world: "Penthouse",
    seconds: 9,
    film: 60,
    flight: [
      [0, [4.6, 0.6, -1.9], [0, 0.1, -3.2]],
      [9, [2.2, 0.75, -0.2], [-0.4, 0.45, -3.6]],
    ],
    guests: [
      guest(4, { at: [-1.5, -3.1], yaw: 1.5, talks: [[1, 4]] }),
      guest(8, { at: [-0.6, -3.7], yaw: 2.3 }),
      guest(2, { at: [0.7, -3.3], yaw: -1.7, talks: [[4.6, 7.4]], waves: [[4.6, 0], [5.2, 1], [7, 1], [7.6, 0]] }),
      guest(5, { at: [-0.5, -2.4], yaw: 0.3, waves: LAUGHS, hops: LAUGHS }),
      guest(9, { at: [-2.6, -2.5], yaw: 1.2 }),
    ],
    time: still(1.8),
    shade: still(1),
    tags: still(1),
  },
  // Two knocks, and the controllers are a gamepad: as whoever holds them sees it.
  knock: {
    world: "Penthouse",
    seconds: 11,
    on: "supertuxkart",
    film: 35.1,
    flight: [
      [0, [0, 0.06, -0.1], [0, 0.32, -4.8], 0.66],
      [2.6, [0, 0.06, -0.1], [0, 0.34, -4.8], 0.66],
      [11, [0, 0.07, -0.13], [0, 0.36, -4.8], 0.63],
    ],
    knocks: [[0.9, 0], [1.25, 1], [1.5, 0.45], [1.75, 1], [2.3, 0]],
    guests: [],
    time: still(2),
    shade: still(1),
  },
};
