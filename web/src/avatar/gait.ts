//! src/avatar/gait.rs: how someone walks. What their feet do, and what the
//! rest of the body does with them, worked out from how their head moves over
//! the floor.
//!
//! One round is two steps. The left foot leaves the floor as it begins and
//! the right one half a round later, and one that is on the floor stays where
//! it is until it leaves.
import { type Point, TAU, clamp, dot, wrap } from "../ui/geom.ts";
import { ACROSS, type Turn, UP, about, add, length, lerp, scale, sub, then, unit } from "./turn.ts";

const WALKS = [0.3, 0.15] as const;
const FULL = 0.7;
const FASTEST = 4;
const FOLLOWS = 9;
const LATE = 3;
const STRAY = 0.18;
const PIVOT = 0.6;
const STEP = 0.26;
const JUMP = 0.7;
const LIFT = [0.075, 0.05] as const;
const HEEL = 0.3;
const TOES = 0.65;
const BALL = 0.14;
const PASS = 0.11;
const SINK = 0.65;
const HOP = 0.09;
/** Legs that hang trail behind by the way that takes so many seconds, and their
 *  toes point down this far. */
const TRAILS = 0.12;
const POINTS = 0.6;

interface Foot {
  at: Point;
  from: Point;
  yaw: number;
  /** How far the toes point down. */
  roll: number;
  /** How far through its step it is. */
  step: number;
}
/** What there is to know of a step, for all that goes along with it. */
export interface Stride {
  /** How much of a walk it is, from 0 to 1. */
  much: number;
  /** Which way they go, and how far that is ahead and to the left. */
  way: Point;
  along: [number, number];
  /** How far they get in one round, and the share of it that a foot is off
   *  the floor for. */
  long: number;
  air: number;
  /** How far a foot is ahead of the hips when it lands. */
  lead: number;
  /** How far ahead the left leg is, from -1 to 1. */
  left: number;
  /** How far the eyes go up, and what the hips go from under the head by. */
  up: number;
  lean: Point;
  sway: number;
}
const smooth = (t: number) => t * t * (3 - 2 * t);
const part = (v: number) => v - Math.floor(v);
const ahead = (yaw: number): Point => [Math.sin(yaw), 0, Math.cos(yaw)];
const still = (): Stride => ({
  much: 0,
  way: [0, 0, 0],
  along: [0, 0],
  long: 0,
  air: 0,
  lead: 0,
  left: 0,
  up: 0,
  lean: [0, 0, 0],
  sway: 0,
});
/** How far a leg is ahead as the body sees it, which is what the trunk and
 *  the arms go against. */
export const swing = (s: Stride): number => s.left * s.along[0] * s.much;
/** How much further round the body is than the head, which faces `yaw`. */
export const round = (s: Stride, yaw: number): number =>
  0.4 * Math.sin(2 * wrap(Math.atan2(s.way[0], s.way[2]) - yaw)) * s.much;

export class Gait {
  private was: Point | null = null;
  /** Over the floor, and the same a little later. */
  private speed: Point = [0, 0, 0];
  private late: Point = [0, 0, 0];
  private walks = false;
  /** How much their legs hang, over the floor or in water. */
  private hang = 0;
  /** How far through a round they are, and how far they came just now. */
  private round = 0;
  private by = 0;
  private feet: [Foot | null, Foot | null] = [null, null];
  now = still();

  /** How far they got just now, over the floor. */
  got(since: number): Point {
    return scale(this.speed, since);
  }
  /** They sit, or are only shown. */
  stop(): void {
    this.was = null;
    [this.speed, this.late] = [[0, 0, 0], [0, 0, 0]];
    this.walks = false;
    [this.round, this.by] = [0, 0];
    this.feet = [null, null];
    this.now = still();
  }
  /** Go on to where their head is now. `legs` is how long those are, or would
   *  be if they had any, and `yaw` is where the body faces. Nobody walks by as much
   *  as their legs hang, which `air` is. */
  go(head: Point, yaw: number, legs: number, has: boolean, hang: number, since: number): void {
    if (since <= 0) return;
    this.hang = hang;
    const [x, , z] = this.was ? sub(head, this.was) : [0, 0, 0];
    const moved: Point = [x, 0, z];
    this.was = [...head];
    if (length(moved) > JUMP) [this.speed, this.late] = [[0, 0, 0], [0, 0, 0]];
    else {
      const fast = length(moved) / since;
      const now = scale(moved, FASTEST / Math.max(fast, FASTEST) / since);
      const soon = (k: number) => 1 - Math.exp(-since * k);
      this.speed = lerp(this.speed, now, soon(FOLLOWS));
      this.late = lerp(this.late, this.speed, soon(LATE));
    }
    const fast = length(this.speed);
    const walked = this.walks;
    this.walks = fast > WALKS[walked ? 1 : 0];
    const way = unit(this.speed);
    const [s, c] = [Math.sin(yaw), Math.cos(yaw)];
    const along: [number, number] = [way[0] * s + way[2] * c, way[0] * c - way[2] * s];
    // Legs swing at their own pace: longer ones take fewer steps, and more
    // speed is in part a longer step and in part a quicker one.
    const pace = fast / Math.sqrt(9.81 * legs);
    const short = (1 - 0.25 * Math.abs(along[1])) * (1 - 0.2 * Math.max(-along[0], 0));
    const air = 0.36 + 0.12 * Math.min(pace, 1);
    const long = Math.min(2 * pace ** 0.6 * legs * short, legs / (1 - air));
    const lead = (long * (1 - air)) / 2;
    if (this.walks && !walked) {
      // The foot that is further behind goes first.
      const [left, right] = this.feet.map((f) => (f ? dot(f.at, way) : 0)) as [number, number];
      this.round = right < left ? 0.5 : 0;
    }
    this.by = this.walks ? (fast * since) / Math.max(long, 1e-3) : 0;
    this.round = part(this.round + this.by);
    const much = smooth(Math.min(fast / FULL, 1)) * (1 - hang);
    const angle = TAU * (this.round - air / 2);
    const [left, over] = [Math.sin(angle), Math.cos(angle)];
    const low = legs - Math.sqrt(Math.max(legs * legs - lead * lead, 0));
    const lean = add(scale(this.speed, 0.03), sub(this.speed, this.late), 0.07);
    const most = 0.14 / Math.max(length(lean), 0.14);
    this.now = {
      much,
      way,
      along,
      long,
      air,
      lead,
      left,
      // Highest as one leg passes the other.
      up: has
        ? -SINK * low * (0.25 + 0.75 * left * left) * much
        : HOP * legs * (1 - left * left) * much,
      lean: scale(lean, most * legs * (1 - hang)),
      // Over the leg that is on the floor.
      sway: -over * legs * much * (has ? 0.028 : 0.1),
    };
  }
  /** Where the ankle of a foot is that belongs at `home` while they stand, and
   *  how the foot is turned. The left one is 0. */
  foot(i: 0 | 1, home: Point, yaw: number, legs: number, since: number): [Point, Turn] {
    const { now, walks } = this;
    const steps = (this.feet[1 - i]?.step ?? 1) < 1;
    const far = (f: Foot) => length(sub([home[0], f.at[1], home[2]], f.at));
    let foot = this.feet[i]!;
    if (!foot || far(foot) >= Math.max(JUMP, legs)) foot = { at: home, from: home, yaw, roll: 0, step: 1 };
    const side = i === 0 ? 1 : -1;
    const at = part(this.round + i / 2);
    const up = walks && at < now.air;
    if (foot.step >= 1) {
      const off = far(foot) > STRAY * legs || Math.abs(wrap(yaw - foot.yaw)) > PIVOT;
      // One that would only just get off the floor waits for its turn.
      if ((up && at < now.air * 0.7) || (!walks && off && !steps)) [foot.from, foot.step] = [foot.at, 0];
    }
    if (foot.step < 1) {
      // How much of what is left of the step they do now.
      const left = now.air - (at - this.by);
      const by = up ? this.by / Math.max(left, 1e-6) : since / STEP / (1 - foot.step);
      foot.step = by < 1 ? foot.step + (1 - foot.step) * by : 1;
      foot.yaw += wrap(yaw - foot.yaw) * Math.min(by, 1);
      let to = home;
      if (walks) {
        // Where the hips will be by then, and ahead of that.
        to = add(to, now.way, now.lead + Math.max(now.air - at, 0) * now.long);
        to = add(to, ahead(yaw), side * PASS * legs * Math.abs(now.along[1]));
      }
      const t = foot.step;
      foot.at = lerp(foot.from, to, smooth(t));
      foot.at[1] += (LIFT[0] + LIFT[1] * now.much) * legs * Math.sin(Math.PI * t);
    }
    // The heel leaves the floor first and is back on it first.
    let roll = 0;
    if (walks && foot.step < 1) roll = TOES + (-HEEL - TOES) * smooth(foot.step);
    else if (walks) {
      const t = Math.max(at - now.air, 0) / (1 - now.air);
      roll = TOES * smooth(Math.max((t - 0.55) / 0.45, 0)) - HEEL * Math.max(1 - t / 0.15, 0);
    }
    roll *= Math.max(now.along[0], 0) * now.much;
    if (this.hang > 0) {
      foot.at = lerp(foot.at, add(home, this.late, -TRAILS), this.hang);
      foot.yaw += wrap(yaw - foot.yaw) * this.hang;
    }
    foot.roll += (roll - foot.roll) * (1 - Math.exp(-since * 25));
    this.feet[i] = foot;
    const down = clamp(foot.roll, 0, Math.PI);
    const ankle = add(foot.at, ahead(foot.yaw), BALL * legs * (1 - Math.cos(down)));
    ankle[1] += BALL * legs * Math.sin(down);
    return [ankle, then(about(UP, foot.yaw), about(ACROSS, foot.roll + POINTS * this.hang))];
  }
}
