//! src/environment.rs, and what the interface knows of src/environment/world.rs.
//! `bun run sync` has the rooms' plans and screens.
import type { Environment, World } from "../contract.ts";
import { environments } from "../../generated/ui/index.json";
import worlds from "../../generated/worlds.json";
import { type Matrix, type Pair, type Point, Pose, aimed } from "./geom.ts";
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
  inPenthouse: boolean;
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
export const inPenthouse = (w: World): boolean => MODELS[w].inPenthouse;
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
