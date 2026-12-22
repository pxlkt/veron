//! src/environment.rs, and what the interface knows of src/environment/world.rs.
//! `bun run sync` has the rooms' plans and screens.
import type { Environment, Sky, World } from "../contract.ts";
import { environments } from "../../generated/ui/index.json";
import worlds from "../../generated/worlds.json";
import { type Matrix, type Pair, type Point, Pose, aimed, clamp } from "./geom.ts";
import type { Desktop } from "./mod.ts";
export type { Environment, Room, World } from "../contract.ts";

/** `Environment::ALL` in Rust, and `World::ALL` below. */
export const ENVIRONMENTS = environments.map((e) => e.key as Environment);
/** There is no picture of the real world to be had. */
export function thumbnail(e: Environment): boolean {
  return environments.some((v) => v.key === e && v.picture);
}
/** A room from above, in meters in its own frame. */
export interface Plan {
  outline: Pair[];
  stage: Pair[];
  /** The ends of the screen. One that is far away is drawn nearer. */
  screen: [Pair, Pair];
  seats: Seat[];
  /** The seat the room is built round, which is taken at first. */
  home: number;
}
export interface Seat {
  row: string;
  number: number;
  /** Where the eyes of someone in it are. */
  eye: Point;
  /** The chair from above, in x and z. */
  shape: Pair[];
}
export interface Screen {
  center: Point;
  half: Pair;
  /** Yaw, pitch and roll. */
  angles: Point;
}
interface Model {
  name: string;
  hasDaylight: boolean;
  level: boolean;
  plan: Plan;
  screen: Screen;
}
const MODELS = worlds as unknown as Record<World, Model>;
export const WORLDS = Object.keys(worlds) as World[];
export function nameOf(of: World | Environment): string {
  return of in MODELS ? MODELS[of as World].name : environments.find((v) => v.key === of)!.name;
}
export const plan = (w: World): Plan => MODELS[w].plan;
export const screen = (w: World): Screen => MODELS[w].screen;
/** Whether the time of day can be seen from it. */
export const hasDaylight = (w: World): boolean => MODELS[w].hasDaylight;
/** Whether the room stays level when the desktop leans back. */
export const level = (w: World): boolean => MODELS[w].level;
/** `Screen::pose` in Rust. */
export function screenPose({ center, angles: [yaw, pitch, roll] }: Screen): Matrix {
  const pose = Pose(aimed(center, yaw, pitch));
  return pose.about(center, pose.axis(2), roll);
}
/** The viewer in this seat, level and facing the way it does. */
export function seatFrame(w: World, seat: number): Matrix {
  return aimed(plan(w).seats[seat]!.eye, screen(w).angles[0], 0);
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
      frame: d.layout.frame(),
    };
  }
}
