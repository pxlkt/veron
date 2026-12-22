//! src/hold.rs: something in the hand. The laser slides the point it holds
//! straight over the plane the thing faced along, and that plane comes and goes
//! with the hand and with the stick. Taken round the user it swings round them
//! at the distance it has, and turns to face them.
import { type Matrix, type Pair, type Point, Pose, clamp, cross, dot, wrap } from "./geom.ts";

/** The stick pushes or pulls what is held at up to this many meters a second. */
const PUSH = 1;
/** The stick does nothing within this deflection. */
const DEAD = 0.15;
/** How near to the hand and how far from it the held point goes. */
const REACH: Pair = [0.2, 9];
/** Past 30° from straight at the plane, the held point stops running away along
 *  it and swings round at the distance it has there. */
const GRAZING = 0.866;
/** It does so softly, over this much of the cosine. */
const SOFT = 0.4;
/** Gone this far round the user, as an angle from their eyes, what faced them
 *  where it was taken faces them again. */
const SLIDE = 0.3;
/** What was askew takes this many times that angle, where it is more. */
const UNWIND = 3;
/** A thing whose direction from the eyes has less than the first of these across
 *  it keeps the way round it has there, and one with more than the second is
 *  level. */
const LEVEL: Pair = [0.05, 0.4];
/** From the first of these on, the share of the distance that the held point is
 *  aside gives way, and it never passes both together. */
const ARM: Pair = [0.7, 0.2];
/** The user's eyes move this far before what is held turns with them. */
const LEASH = 0.25;
/** Reaching a meter along the laser moves what is held by this many times its
 *  distance, where that is more than the meter. */
const EXTEND = 3;
/** What is shown follows the hand in two steps, each this many seconds behind
 *  the one before. */
const EASE = 0.045;

/** Where something in the hand is shown, on its way to where the hand has it. */
export class Trail {
  private between: Matrix;
  constructor(public at: Matrix) {
    this.between = at;
  }
  step(to: Matrix, dt: number): Matrix {
    const share = 1 - Math.exp(-dt / EASE);
    this.between = Pose(this.between).blend(to, share);
    this.at = Pose(this.at).blend(this.between, share);
    return this.at;
  }
}
/** How far the stick, which is up from 0 to 1, pushes what is held in `dt`
 *  seconds. */
export function push(stick: number, dt: number): number {
  return Math.abs(stick) > DEAD ? stick * PUSH * dt : 0;
}
/** Who a thing is turned to: where their eyes are in the room, and the way that
 *  is up for them. */
export interface User {
  eyes: Point;
  up: Point;
}
const three = (f: (i: number) => number): Point => [f(0), f(1), f(2)];
/** The way from `a` to `b`. */
const between = (a: Point, b: Point): Point => three((i) => b[i]! - a[i]!);
/** `at`, brought within `slack` of `to`. */
function trailing(at: Point, to: Point, slack: number): Point {
  const away = between(at, to);
  const share = Math.max(1 - slack / Math.max(Math.hypot(...away), 1e-6), 0);
  return three((i) => at[i]! + away[i]! * share);
}
/** It faces the user with its middle: `middle` in Rust, which has groups that
 *  do it with another part. */
export class Hold {
  /** Where it stood when it was taken. */
  private start: Matrix;
  /** The point held, as the thing sees it. */
  readonly arm: Point;
  /** The way out of the plane the point slides over, toward the hand. */
  private normal: Point;
  /** How far the plane is from the hand. */
  private depth: number;
  /** Where the hand was last. */
  private hand: Point;
  /** How straight the laser met the plane where it was taken, as a cosine. */
  private straight: number;
  /** Where the user's eyes are taken to be: `LEASH` from them at most. */
  private eyes: Point;
  /** The way from the eyes to the held point when it was taken. */
  private way: Point;
  /** How far it was from facing the user then, as an angle. */
  private askew: number;
  /** The farthest it has gone round them since. */
  private gone = 0;
  /** `user` takes hold of what stands at `pose` where `ray` meets it, `length`
   *  along. */
  constructor(
    /** Where the thing stands in the room. */
    public pose: Matrix,
    ray: Matrix,
    length: number,
    user: User,
  ) {
    const [hand, back, facing] = [Pose(ray).origin(), Pose(ray).axis(2), Pose(pose).axis(2)];
    // Something edge on has no plane worth sliding over: it moves across the
    // laser instead.
    this.normal = dot(facing, back) > 0.2 ? facing : back;
    const level = dot(this.normal, back);
    const held = three((i) => hand[i]! - back[i]! * length);
    this.start = pose;
    this.arm = Pose(Pose(pose).inverse()).apply(held);
    [this.depth, this.hand, this.straight, this.eyes] = [length * level, hand, level, user.eyes];
    this.way = between(user.eyes, held);
    this.askew = Pose(this.facing(held, user.up)).turnTo(pose)[1];
  }
  /** Follow the hand to `ray`, pushed `push` meters away along it, and turn to
   *  `user` on the way round them. */
  follow(ray: Matrix, push: number, user: User): Matrix {
    const [hand, back] = [Pose(ray).origin(), Pose(ray).axis(2)];
    const level = this.level(back);
    let length = this.depth / level;
    // Only a move along the laser reaches: one across it carries.
    const moved = between(this.hand, hand);
    this.hand = hand;
    const along = -dot(moved, back);
    const reach = along ** 3 / Math.max(dot(moved, moved), 1e-12);
    push += reach * Math.max(EXTEND * length - 1, 0);
    if (push !== 0) {
      length = clamp(length + push, ...REACH);
      this.depth = length * level;
    }
    const held = three((i) => hand[i]! - back[i]! * length);
    this.eyes = trailing(this.eyes, user.eyes, LEASH);
    const [a, b] = [this.way, between(this.eyes, held)];
    this.gone = Math.max(this.gone, Math.atan2(Math.hypot(...cross(a, b)), dot(a, b)));
    this.pose = this.under(this.turned(held, this.facing(held, user.up)), held);
    return this.pose;
  }
  /** Let go of with the held point at `held`, it faces the user as they are now,
   *  squarely. */
  squared(held: Point, user: User): Matrix {
    this.eyes = user.eyes;
    this.pose = this.under(this.facing(held, user.up), held);
    return this.pose;
  }
  /** How straight a laser out of `back` is taken to meet the plane: as it does,
   *  and past where grazing begins no less than there. */
  private level(back: Point): number {
    const [straight, edge] = [dot(this.normal, back), Math.min(this.straight, GRAZING)];
    const soft = clamp(0.7 * (this.straight - edge), 1e-6, SOFT);
    const near = Math.max(soft - Math.abs(straight - edge), 0);
    return Math.max(straight, edge) + (near * near) / (4 * soft);
  }
  /** `at` with the held point brought to `held`. */
  private under(at: Matrix, held: Point): Matrix {
    const now = Pose(at).apply(this.arm);
    return at.map(([a, b, c, v], i) => [a, b, c, v + held[i]! - now[i]!]) as Matrix;
  }
  /** The way it would face the user squarely, held at `held`: from how it was
   *  taken, turned no more than that needs and then made level. */
  private facing(held: Point, up: Point): Matrix {
    const way = between(held, this.eyes);
    const far = Math.hypot(...way);
    if (far < 0.05) return this.pose;
    const out = three((i) => way[i]! / far);
    // Where the eyes are from the held point, as the thing sees them when they
    // are straight before it.
    const aside = Math.hypot(this.arm[0], this.arm[1]) / far;
    const [from, over] = ARM;
    const share =
      aside > from ? (from + over * Math.tanh((aside - from) / over)) / aside / far : 1 / far;
    const [x, y] = [-this.arm[0] * share, -this.arm[1] * share];
    const z = Math.sqrt(1 - x * x - y * y);
    const start = Pose(this.start);
    const seen = three((i) => start.axis(0)[i]! * x + start.axis(1)[i]! * y + start.axis(2)[i]! * z);
    const side = cross(seen, out);
    const sin = Math.hypot(...side);
    const axis = sin > 1e-6 ? three((i) => side[i]! / sin) : start.axis(1);
    const at = start.about(held, axis, Math.atan2(sin, dot(seen, out)));
    // Level is where its own x is, turned about the line to the eyes.
    const [across, high] = [Pose(at).axis(0), dot(out, up)];
    const fixed = dot(out, across) * high;
    const [a, b] = [dot(across, up) - fixed, dot(cross(out, across), up)];
    const by = Math.acos(clamp(-fixed / Math.max(Math.hypot(a, b), 1e-6), -1, 1));
    const level = (turn: number) => Pose(at).about(held, out, turn);
    const upright = (turn: number) => dot(Pose(level(turn)).axis(1), up);
    const [one, two] = [1, -1].map((side) => wrap(Math.atan2(b, a) + side * by)) as Pair;
    const turn = upright(one) > upright(two) ? one : two;
    const flat = Math.sqrt(Math.max(1 - high * high, 0));
    const t = clamp((flat - LEVEL[0]) / (LEVEL[1] - LEVEL[0]), 0, 1);
    return level(turn * t * t * (3 - 2 * t));
  }
  /** How it is turned when it is held at `held` and to face the user would be
   *  turned as `to`. It keeps all of what it is off by where it was taken, and
   *  ever less of it the farther it has gone from there. */
  private turned(held: Point, to: Matrix): Matrix {
    const [axis, off] = Pose(to).turnTo(this.start);
    const t = Math.min(this.gone / Math.max(SLIDE, UNWIND * this.askew), 1);
    return Pose(to).about(held, axis, off * (1 - t * t * (3 - 2 * t)));
  }
}
