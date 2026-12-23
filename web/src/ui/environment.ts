//! src/environment.rs, and what the interface knows of src/environment/world.rs.
//! `bun run sync` has the rooms' plans and screens.
import type { Environment, Placement, Room, Sky, World } from "../contract.ts";
import { environments } from "../../generated/ui/index.json";
import worlds from "../../generated/worlds.json";
import type { Rest } from "../avatar/figure.ts";
import { type Matrix, type Pair, type Point, Pose, aimed, clamp } from "./geom.ts";
import type { Desktop } from "./mod.ts";
import type { Area, Ground } from "./walk.ts";
export type { Environment, Room, World } from "../contract.ts";

/** `Environment::ALL` in Rust, and `World::ALL` below. */
export const ENVIRONMENTS = environments.map((e) => e.key as Environment);
/** There is no picture of the real world to be had. */
export function thumbnail(e: Environment): boolean {
  return environments.some((v) => v.key === e && v.picture);
}
/** `Plan` in Rust: a room from above, in meters in its own frame. */
export interface Plan {
  outline: Pair[];
  /** The walls inside it, from one end to the other. */
  inside: [Pair, Pair][];
  /** Each place in it that a film is watched from. */
  parts: Part[];
  seats: Seat[];
  /** The seat the room is built round, which is taken at first. */
  home: number;
  ground: Ground;
}
/** A room, or a place in one, with a screen of its own. */
export interface Part {
  /** What it is called on the plan, and where that is written. */
  label: [string, Pair] | null;
  screen: Screen;
  /** The other screens in the room that have the film on as well. */
  copies: Screen[];
  /** What stands under the screen. */
  stage: Pair[];
  /** The ends of the screen. One that is far away is drawn nearer. */
  across: [Pair, Pair];
  area: Area;
  /** How it is on the plan if it is far from the others: its walls, as a closed
   *  line, where the first of its corners is drawn, and how many times as large
   *  it is. */
  chart: { outline: Pair[]; at: Pair; times: number } | null;
}
export interface Seat {
  /** Which of the plan's parts it is in. */
  part: number;
  row: string;
  number: number;
  /** Where the eyes of someone in it are. */
  eye: Point;
  /** Which way they face, as `aimed` turns: the screen, or nearly. */
  yaw: number;
  /** What holds them there. */
  rest: Rest;
  /** The chair from above, in x and z. */
  shape: Pair[];
}
export interface Screen {
  center: Point;
  half: Pair;
  /** Yaw, pitch and roll. */
  angles: Point;
}
/** `Item` in src/environment/world/file.rs: something to take along, which is
 *  worn round the waist. */
export interface Item {
  name: string;
  /** What the button says to take it, and to put it back. */
  take: string;
  leave: string;
  /** The middle of each pile of them and how wide it is to either side, and how
   *  high they are. */
  piles: Point[];
  high: number;
  /** How far above the water the eyes of whoever wears it stay. */
  floats: number | null;
}
interface Model {
  name: string;
  hasDaylight: boolean;
  plan: Plan;
  items: Item[];
  /** What a world that is a file has in place of code of its own. */
  own?: { tiles: number; sounds: string[] };
  ambience: (string | null)[];
}
const MODELS = worlds as unknown as Record<World, Model>;
export const WORLDS = Object.keys(worlds) as World[];
export function nameOf(of: World | Environment): string {
  return of in MODELS ? MODELS[of as World].name : environments.find((v) => v.key === of)!.name;
}
export const plan = (w: World): Plan => MODELS[w].plan;
export const itemsOf = (w: World): Item[] => MODELS[w].items;
/** What its parts sound like, if a file says so. */
export const soundsOf = (w: World): string[] | null => MODELS[w].own?.sounds ?? null;
/** What each part of it is heard to do by itself, of assets/ambience. */
export const ambienceOf = (w: World): (string | null)[] => MODELS[w].ambience;
/** Whether the time of day can be seen from it. */
export const hasDaylight = (w: World): boolean => MODELS[w].hasDaylight;
/** One in a part stays in it this far past where it ends, so that nobody is in
 *  two by turns at the door. */
const PAST = 0.35;
/** The part someone at `at` is in, who was in `was`. */
export function partAt({ parts }: Plan, [x, , z]: Point, was: number): number {
  const within = ({ area: [a, b] }: Part, by: number) =>
    Math.min(x - a[0], b[0] - x) > -by && Math.min(z - a[1], b[1] - z) > -by;
  if (within(parts[was]!, PAST)) return was;
  const i = parts.findIndex((p) => within(p, 0));
  return i < 0 ? was : i;
}
/** Whether one of the walls inside stands between two places. */
export function between({ inside }: Plan, a: Pair, b: Pair): boolean {
  // Which side of the line from `p` to `q` a place is on.
  const side = (p: Pair, q: Pair, r: Pair) =>
    (q[0] - p[0]) * (r[1] - p[1]) > (q[1] - p[1]) * (r[0] - p[0]);
  return inside.some(([c, d]) => side(a, b, c) !== side(a, b, d) && side(c, d, a) !== side(c, d, b));
}
/** Where a place is on the plan. */
export function drawn({ parts }: Plan, at: Pair): Pair {
  for (const { chart } of parts) {
    if (!chart) continue;
    const { outline, times } = chart;
    const holds = (i: 0 | 1) =>
      outline.some((p) => p[i] <= at[i] + 1e-3) && outline.some((p) => p[i] >= at[i] - 1e-3);
    const from = outline[0]!;
    if (holds(0) && holds(1))
      return [chart.at[0] + (at[0] - from[0]) * times, chart.at[1] + (at[1] - from[1]) * times];
  }
  return at;
}
/** `Screen::pose` in Rust. */
export function screenPose({ center, angles: [yaw, pitch, roll] }: Screen): Matrix {
  const pose = Pose(aimed(center, yaw, pitch));
  return pose.about(center, pose.axis(2), roll);
}
/** Where else in the room what is at `place` on its screen is seen: `Room::copies`
 *  in Rust. */
export function copies({ world, part, frame, amount }: Room, place: Placement): Placement[] {
  const { screen, copies } = plan(world).parts[part]!;
  // They are of the room, and none are there before it is.
  if (amount <= 0.5 || !copies.length) return [];
  const on = Pose(Pose(place.pose).within(Pose(frame).then(screenPose(screen))));
  return copies.map((to) => {
    const k = Math.min(to.half[0] / screen.half[0], to.half[1] / screen.half[1]);
    const there = on.squared().map((r) => [r[0], r[1], r[2], r[3] * k]) as Matrix;
    return {
      pose: Pose(Pose(Pose(frame).then(screenPose(to))).then(there)).squared(),
      size: [place.size[0] * k, place.size[1] * k],
      curve: place.curve,
    };
  });
}
/** The viewer in this seat, level and facing the way it does. */
export function seatFrame(w: World, seat: number): Matrix {
  const { eye, yaw } = plan(w).seats[seat]!;
  return aimed(eye, yaw, 0);
}
/** Environments cross-fade when switched. */
const SWITCH = 0.9;
/** Follows the desktop's environment: what it is, what it is fading from,
 *  and the time it runs on. */
export class Clock {
  private start = performance.now();
  private shown: Environment | null = null;
  private previous: Environment = ENVIRONMENTS[0]!;
  private switched = -SWITCH;
  /** `lit` says whether the theater screen has a picture to glow with. */
  sky(d: Desktop, lit: boolean): Sky {
    const s = d.shell;
    const seconds = (performance.now() - this.start) / 1000;
    const { environment } = s;
    if (this.shown !== null && this.shown !== environment)
      [this.previous, this.switched] = [this.shown, seconds];
    this.shown = environment;
    const fade = clamp((seconds - this.switched) / SWITCH, 0, 1);
    return {
      room: s.theater.world(d.now, d.layout.stands()),
      environment,
      previous: this.previous,
      fade: fade * fade * (3 - 2 * fade),
      shade: s.shade,
      glow: lit ? s.theater.glowing : null,
      seconds,
      frame: d.layout.ground(),
    };
  }
}
