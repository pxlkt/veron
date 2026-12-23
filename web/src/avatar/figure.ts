//! src/avatar/figure.rs: someone in their avatar, as they are at this moment.
//! The head goes where theirs is, the hands reach for theirs, and the rest
//! follows from the seat they are in, or from how they walk.
//!
//! All of it is worked out as the model has its axes, y up and facing +z,
//! from where the seat's eyes are.
import { type Matrix, type Point, Pose, TAU, clamp, dot, wrap } from "../ui/geom.ts";
import { Gait, round, swing } from "./gait.ts";
import { type Closed, SHUT, most, wrist } from "./hold.ts";
import { CORNER, REST } from "./model.ts";
import { type Arm, type Chain, type Leg, type Rig, TALL, full, small as smallOf, way } from "./rig.ts";
import {
  ACROSS,
  NONE,
  type Turn,
  UP,
  about,
  add,
  axes,
  back,
  between,
  frame,
  length,
  lerp,
  mix,
  nearest,
  scale,
  sub,
  then,
  turn,
  twist,
  unit,
} from "./turn.ts";

const DOWN: Point = [0, -1, 0];
const AHEAD: Point = [0, 0, 1];

/** How they are, all in meters from the seat's eyes. */
/** Who stands has their feet on the floor, or they hang by so much of `air`, from 0
 *  to 1, over it or in water. Then `floor` is as far down as they hang. */
export type Stance = "Shown" | { Standing: { floor: number; air: number } } | { Seated: Rest };
export interface Rest {
  /** How far down the cushion is, how far behind the eyes the back of the seat
   *  rises from it, and how far that leans back, from upright. */
  cushion: number;
  back: number;
  lean: number;
  /** How far ahead the cushion ends. */
  front: number;
  /** How far down the floor is, or what the legs lie on. */
  feet: number;
  /** The legs lie along it. */
  lying: boolean;
  arms: Arms | null;
}
/** What the arms of someone who sits lie on. */
export interface Arms {
  /** How far to either side they begin, and how wide they are. */
  apart: number;
  wide: number;
  /** How far down their top is, and how far ahead they end. */
  top: number;
  front: number;
}
/** Up along the back of the seat, and away from it. */
function backOf({ lean }: Rest): [Point, Point] {
  const [s, c] = [Math.sin(lean), Math.cos(lean)];
  return [[0, c, -s], [0, s, c]];
}
/** Where the back of the seat and the cushion meet. */
const corner = (rest: Rest): Point => [0, -rest.cushion, -rest.back];
/** What is this thick and swings is on the seat rather than in it. */
function keep(rest: Rest, at: Point, thick: number): Point {
  const [, off] = backOf(rest);
  const into = thick - dot(sub(at, corner(rest)), off);
  if (into > 0 && at[1] > -rest.cushion - thick) at = add(at, off, into);
  // Past the front of the cushion there is room down to the floor.
  const low = at[2] < rest.front || rest.lying ? rest.cushion : rest.feet;
  let [x, y, z] = at;
  y = Math.max(y, thick - low);
  const { arms } = rest;
  if (arms && y < thick - arms.top && z < arms.front) {
    const most = Math.max(arms.apart - thick, 0);
    x = clamp(x, -most, most);
  }
  return [x, y, z];
}
export type Curls = [number[], number[]];
/** What is known of them now. */
export interface Now {
  head: Matrix;
  hands: [Matrix | null, Matrix | null];
  /** How far each finger is curled, from the thumb on. */
  curls: Curls;
  /** Whether the controllers are seen in their hands. */
  holds: boolean;
  stance: Stance;
  /** They have a ring round their waist, as `worn` in src/ui/walk.ts has it. */
  ring: boolean;
  /** How open, wide and round the mouth is. */
  mouth: [number, number, number];
  expression: string | null;
}
/** Where every bone is and how it is turned from its rest. */
interface Posed {
  at: Point[];
  turns: Turn[];
}
const STRAIGHT = 0.995;
const KEEPS = [0, 0, 0.75, 0.8, 0.8];
const CLOSES = 12;
const CURLS = 20;
/** How far down a head turns that has the chest go along with it. */
const NODS = 0.35;
const ELBOW: Point = [0.35, -0.8, -0.45];
const SHRUG = 0.14;
const FOLLOW = [0.22, 0.55] as const;
export const RELAXED = [0.15, 0.2, 0.25, 0.3, 0.35];
/** What fingers do whose controller only guesses at them, from what of it is
 *  touched and held: the thumb rests on it, the index finger on its trigger and
 *  the others hold it. Together those mean what they do in VRChat, so that who
 *  knows it there can wave, point and more here. */
export function gesture(curls: number[]): number[] {
  const [thumb, pulls] = [curls[0]! > 0.5, curls[1]! > 0.75];
  const [holds, points] = [curls[2]! > 0.5, curls[1]! < 0.2];
  // Pointing or a finger gun, a thumbs up, and a fist.
  if (holds && points) return [thumb ? 1 : 0, 0, 1, 1, 1];
  if (holds && !thumb) return [0, 1, 1, 1, 1];
  if (holds && pulls) return [1, 1, 1, 1, 1];
  // Victory or an open hand, and rock and roll.
  if (!holds && points) return thumb ? [1, 0, 0, 1, 1] : [0, 0, 0, 0, 0];
  if (!holds && thumb && pulls) return [1, 0, 1, 1, 0];
  return curls;
}
const ROUND = 0.7;
/** Whoever sits keeps their hips on the seat, and their back turns this far
 *  round after their head at most, this much of it already at the hips. */
const TWISTS = [1.2, 0.3] as const;
/** Behind oneself is behind either shoulder: which one it was, it stays, until
 *  the head is this far round the other way. */
const EITHER = 2.4;
const TURNS = 9;
const TWIST = 0.13;
const ARMS = 0.42;
const RISE = 0.45;
const LEGS = 0.7;
const BOWS = [0.9, 0.5] as const;
const SLUMPS = 0.88;
const SHIN = 0.05;
const LIES = 0.035;
const FLAT = 1.2;
const SPREAD = [0.1, 0.12, 0.12, 0.14, 0.18];
const ASIDE = [1.25, 0.75, 0.55] as const;
const ROUND_FRONT = [1.35, 1.45, 0.3] as const;
const NARROW = 0.35;
const DROOPS = 0.3;
/** How far below the eyes a ring is that is round the waist of someone as tall
 *  as people are. */
export const WAIST = 0.64;
/** The same for a body without legs, which is mostly head: it sits in the ring where it
 *  is widest, and so higher out of the water. */
const LEGLESS = 0.93;
/** How far below the eyes a ring is, for someone as tall as people are. */
export const waistOf = (build: Build): number => (build.sits ? WAIST : LEGLESS);
/** Where on it a hand lies: to its side, over its middle and ahead of that. */
const ON_RING: Point = [0.36, 0.185, 0.15];
/** A tail goes up over it, and down on the other side. */
const OVER = [1.0, -0.25, -1.35] as const;
const RATE = 120;
const SWINGS = [0.9, 6] as const;
const ALONG = 0.8;
const JUMP = 0.7;
const SHUTS = 0.16;
const SIGHT = [0.16, 0.1] as const;
const CHANGE = 7;
const LIPS = 22;

interface Held {
  at: Point;
  turn: Turn;
  size: number;
}
/** From how the desktop has its axes to how a model does, or back. */
const flip = ([x, y, z]: Point): Point => [-x, y, -z];
function placed(m: Matrix): [Point, Turn] {
  const p = Pose(m);
  const [x, y, z] = [flip(p.axis(0)), flip(p.axis(1)), flip(p.axis(2))];
  return [flip(p.origin()), axes(scale(x, -1), y, scale(z, -1))];
}
const restOf = (rig: Rig): Posed => ({ at: rig.bones.map((b) => b.at), turns: rig.bones.map(() => NONE) });
/** Where a point of the model is that goes with this bone. */
const point = (p: Posed, rig: Rig, bone: number, rest: Point): Point =>
  add(p.at[bone]!, turn(p.turns[bone]!, sub(rest, rig.bones[bone]!.at)), 1);
/** Every bone below those that are `set` goes with the one above it. */
function follow(p: Posed, rig: Rig, set: boolean[]): void {
  for (let i = 0; i < rig.bones.length; i++) {
    const { above, at } = rig.bones[i]!;
    if (above === null || set[i]) continue;
    p.at[i] = point(p, rig, above, at);
    p.turns[i] = p.turns[above]!;
  }
}
/** Two bones that reach from `from` to `to`, and bend toward `pole`. */
interface Bent {
  joint: Point;
  end: Point;
  turns: [Turn, Turn];
}
function bend(ways: [Point, Point], rest: Point, from: Point, to: Point, pole: Point): Bent {
  const [a, b] = [length(ways[0]), length(ways[1])];
  const reach = sub(to, from);
  const along = unit(reach);
  const far = clamp(length(reach), Math.abs(a - b) + 1e-3, (a + b) * STRAIGHT);
  const side = unit(add(pole, along, -dot(pole, along)));
  // Where the joint is along the way, and how far off it.
  const on = (a * a - b * b + far * far) / (2 * far);
  const off = Math.sqrt(Math.max(a * a - on * on, 0));
  const joint = add(add(from, along, on), side, off);
  const end = add(from, along, far);
  const turned = (way: Point, now: Point) => then(frame(now, side), back(frame(way, rest)));
  return { joint, end, turns: [turned(ways[0], sub(joint, from)), turned(ways[1], sub(end, joint))] };
}
export class Figure {
  posed: Posed;
  /** By model, how much of each morph there is. */
  morphs: number[][];
  /** Where the ends of each chain's bones are, and how fast. */
  private swings: [Point, Point][][];
  private yaw = 0;
  private gait = new Gait();
  /** Where their own head was. */
  private was: Point = [0, 0, 0];
  /** How they were before they sat down or got up, where their head was then,
   *  and how far they are from there. */
  private before: { posed: Posed; head: Point; t: number } | null = null;
  private sits = false;
  /** How much of the way their hands have closed round the controllers. */
  private holds = 0;
  /** How much of the way they have come to lie on a ring. */
  private rings = 0;
  /** How much each bone of each finger is curled. */
  private curls = [0, 1].map((): Closed => Array.from({ length: 5 }, () => [0, 0, 0]));
  /** Where those are, how they are turned and how large they are. */
  held: [Held | null, Held | null] = [null, null];
  /** Whether whoever this is looks out of it. Then its head is not seen, and
   *  all of it goes by where that is. */
  own = false;
  private mouth = [0, 0, 0];
  private blink = 1.5;
  private look = [0, 0];
  private still = 1;
  private seed: number;
  /** Expressions that are coming or going, and how much there is of each. */
  private worn = new Map<string, number>();
  private fresh = true;
  constructor(
    readonly rig: Rig,
    seed: number,
  ) {
    this.posed = restOf(rig);
    this.morphs = rig.models.map((m) => [...m.morphs]);
    this.swings = rig.chains.map((c) => c.links.map(() => [[0, 0, 0], [0, 0, 0]]));
    this.seed = (Math.imul(seed, 2654435761) | 1) >>> 0;
  }
  /** Go on to how they are now, `since` seconds after the last time. */
  step(now: Now, since: number): void {
    const { rig } = this;
    since = clamp(since, 0, 0.1);
    const before = this.posed.at[rig.head]!;
    const [goal, set] = [restOf(rig), rig.bones.map(() => false)];
    if (now.stance === "Shown") this.show(goal, set);
    else this.sit(now, now.stance, since, goal, set);
    this.express(now, since, goal, set);
    follow(goal, rig, set);
    const far = length(sub(goal.at[rig.head]!, before)) > JUMP;
    this.settle(now, since, this.fresh || far, goal);
    // Nothing that swings goes through what they lie or stand on.
    this.swing(goal, now.stance, since, this.fresh || far);
    // The controllers go with the hands, wherever those got to.
    for (const [i, arm] of rig.arms.entries()) {
      const held = this.held[i];
      if (!held || !arm) continue;
      const hand = this.posed.turns[arm.hand]!;
      held.turn = then(hand, held.turn);
      held.at = add(this.posed.at[arm.hand]!, turn(hand, held.at), 1);
    }
    this.fresh = false;
  }
  /** Nobody sits one moment and stands the next. */
  private settle(now: Now, since: number, fresh: boolean, goal: Posed): void {
    const sits = now.stance !== "Shown" && "Seated" in now.stance;
    const [here] = placed(now.head);
    const last = this.was;
    this.was = here;
    if (fresh || now.stance === "Shown") this.before = null;
    else if (sits !== this.sits) this.before = { posed: this.posed, head: last, t: 0 };
    this.sits = sits;
    const { before } = this;
    if (!before) return;
    before.t += since / RISE;
    if (before.t >= 1) {
      this.before = null;
      return;
    }
    const k = before.t * before.t * (3 - 2 * before.t);
    // All of them comes along with their head, which looks where it does.
    const moved = sub(here, before.head);
    for (let i = 0; i < goal.at.length; i++) {
      goal.at[i] = lerp(add(before.posed.at[i]!, moved, 1), goal.at[i]!, k);
      if (i !== this.rig.head) goal.turns[i] = mix(before.posed.turns[i]!, goal.turns[i]!, k);
    }
  }
  private show(goal: Posed, set: boolean[]): void {
    for (const [i, arm] of this.rig.arms.entries()) {
      if (!arm) continue;
      const rest = unit(way(this.rig, arm.upper, arm.lower));
      const down = unit([(i === 0 ? 1 : -1) * 0.54, -0.84, 0.04]);
      // One that was made with its arms down stays as it is.
      if (rest[1] > down[1]) {
        goal.turns[arm.upper] = between(rest, down);
        set[arm.upper] = true;
        follow(goal, this.rig, set);
      }
      this.curl(arm, this.closes(i, SHUT, RELAXED, 0), goal, set);
    }
  }
  /** How large they are for someone as tall as people are. */
  small(): number {
    return smallOf(this.rig.eyes);
  }
  /** How large they are, and how they are made to sit. */
  build(): Build {
    const { rig } = this;
    const leg = rig.legs.find((l) => l);
    const sits = {
      long: length(way(rig, rig.trunk[0] ?? rig.head, rig.head)),
      thigh: leg ? length(way(rig, leg.upper, leg.lower)) : 0,
      thick: [rig.seat, rig.back] as [number, number],
      eyes: sub(rig.eyes, rig.bones[rig.head]!.at),
    };
    return { small: this.small(), sits: rig.hips === null ? null : sits };
  }
  private sit(
    now: Now,
    stance: Exclude<Stance, "Shown">,
    since: number,
    goal: Posed,
    set: boolean[],
  ): void {
    const { rig } = this;
    const at = (b: number) => rig.bones[b]!.at;
    const [here, look] = placed(now.head);
    let eyes: Point = [...here];
    const toEyes = sub(rig.eyes, at(rig.head));
    const rest = "Seated" in stance ? stance.Seated : null;
    // The trunk goes from the hips to the head in a line.
    const first = rig.trunk[0] ?? rig.head;
    const spine = way(rig, first, rig.head);
    const torso = length(spine);
    const build = this.build();
    const { small, sits } = build;
    const floor = "Standing" in stance ? stance.Standing.floor : 0;
    // Nobody is taller than they are.
    // How far one who sits leans from how they do is as large as they are.
    if (rest) eyes = add(eyesOf(build, rest), eyes, small);
    else eyes[1] = Math.min(((eyes[1] + floor) * rig.eyes[1]) / TALL, rig.eyes[1]) - floor;
    let legs = 0;
    for (const l of rig.legs)
      if (l) legs = Math.max(legs, length(way(rig, l.upper, l.lower)) + length(way(rig, l.lower, l.foot)));
    const long = Math.max(legs || rig.eyes[1] * LEGS, 0.05);
    if (rest) this.gait.stop();
    else this.gait.go(eyes, this.yaw, long, legs > 0, "Standing" in stance ? stance.Standing.air : 0, since);
    const stride = this.gait.now;
    eyes[1] += stride.up;
    let head = sub(eyes, turn(look, toEyes));
    // Whoever looks at themselves bends all of their neck for it, and their
    // chest stays under and behind their eyes. The head alone would turn round
    // them, and have them look out of their chest.
    const tip = head;
    if (this.own) {
      const down = (rest?.lean ?? 0) - NODS - Math.asin(clamp(turn(look, AHEAD)[1], -1, 1));
      head = sub(eyes, turn(then(look, about(ACROSS, -Math.max(down, 0))), toEyes));
    }
    // They face where the head does, seen from above. Of one that looks
    // straight up or down, its top says where.
    const [nose, top] = [turn(look, AHEAD), turn(look, UP)];
    const facing = add(nose, top, -nose[1]);
    let yaw = Math.atan2(facing[0], facing[2]);
    yaw += round(stride, yaw);
    const seated = rest !== null && rig.hips !== null;
    if (seated) {
      const near = this.fresh || !this.sits ? 0 : this.yaw;
      let off = wrap(yaw);
      if (Math.abs(off) > EITHER && off * near < 0) off = EITHER * Math.sign(near);
      const past = off - clamp(off, -ROUND, ROUND);
      this.yaw = near + (clamp(past, -TWISTS[0], TWISTS[0]) - near) * (1 - Math.exp(-since * TURNS));
    } else if (rig.hips === null || this.fresh) this.yaw = yaw;
    else {
      const off = wrap(yaw - this.yaw);
      const past = off - clamp(off, -ROUND, ROUND);
      this.yaw += past + (off - past) * (1 - Math.exp(-since * (1.5 + 5 * stride.much)));
    }
    const body = about(UP, this.yaw);
    const under = sub(head, turn(body, spine));
    let hips = under;
    if (sits && rest) {
      const { thigh, thick } = sits;
      if (this.own) hips = slouch(rest, torso, thigh, thick, head);
      else {
        // How far their head is from where it is as they lean back.
        const leant = turn(about(ACROSS, -rest.lean), toEyes);
        const moved = add(sub(here, turn(look, toEyes)), leant, 1);
        [hips, head] = seat(rest, torso, thigh, thick, scale(moved, small));
        eyes = add(head, turn(look, toEyes), 1);
      }
    } else if (rig.hips !== null) {
      // Crouched as low as they go, they lean.
      const y = Math.max(under[1], rig.seat - floor);
      const lean = y > under[1] ? Math.sqrt(Math.max(torso * torso - (head[1] - y) ** 2, 0)) : 0;
      const [x, , z] = add(under, turn(body, AHEAD), -lean);
      hips = [x, y, z];
    }
    // Feet belong under where the hips would be without a step in them.
    let still = hips;
    hips = add(add(hips, stride.lean, -1), turn(body, ACROSS), stride.sway);
    const line = sub(head, hips);
    const along = (yaw: number) => {
      const body = about(UP, yaw);
      return rig.trunk.length ? then(between(unit(turn(body, spine)), unit(line)), body) : look;
    };
    const upper = along(this.yaw);
    const stretch = torso > 1e-3 ? length(line) / torso : 1;
    const turned = then(back(upper), look);
    for (const b of rig.trunk) {
      const share = b === rig.chest ? FOLLOW[0] : at(b)[1] > at(rig.chest)[1] ? FOLLOW[1] : 0;
      // The back of someone who sits turns little by little.
      let trunk = upper;
      if (seated && share === 0) {
        const up = way(rig, first, b)[1] / Math.max(way(rig, first, rig.chest)[1], 1e-3);
        trunk = along(this.yaw * (TWISTS[1] + (1 - TWISTS[1]) * clamp(up, 0, 1)));
      }
      goal.at[b] = add(hips, turn(trunk, way(rig, first, b)), stretch);
      goal.turns[b] = then(trunk, mix(NONE, turned, share));
      if (stride.much > 0) {
        const by = b === rig.hips ? -swing(stride) : share > 0 ? swing(stride) : 0;
        goal.turns[b] = then(about(UP, by * TWIST), goal.turns[b]!);
      }
      set[b] = true;
    }
    goal.at[rig.head] = this.own ? tip : head;
    goal.turns[rig.head] = look;
    set[rig.head] = true;
    follow(goal, rig, set);

    // Hands lie on the legs, so those go first.
    this.stand(rest, floor, still, long, since, goal, set);
    const chest = goal.turns[rig.chest]!;
    this.holds += ((now.holds ? 1 : 0) - this.holds) * (1 - Math.exp(-since * CLOSES));
    this.held = [null, null];
    const rung = now.ring && !(rest && seated) ? 1 : 0;
    this.rings += (rung - this.rings) * (this.fresh ? 1 : 1 - Math.exp(-since * CLOSES));
    const ring = add(eyes, UP, -waistOf(this.build()) * small);
    for (const [i, arm] of rig.arms.entries()) {
      if (!arm) continue;
      const side = i === 0 ? 1 : -1;
      let hand: [Point, Turn] | null = null;
      if (now.hands[i]) {
        const [at, turned] = placed(now.hands[i]!);
        const [from, turns] = wrist(arm, i, this.holds, small);
        const far = sub(add(at, turn(turned, from), 1), here);
        if (now.holds)
          this.held[i] = { at: turn(back(turns), scale(from, -small)), turn: back(turns), size: small };
        hand = [add(eyes, far, small), then(turned, turns)];
      }
      const lies = turn(body, scale([side * ON_RING[0], ON_RING[1], ON_RING[2]], small));
      const flat = then(body, frame([-side * 0.8, -0.25, 1], [side * 0.3, -1, 0]));
      const idle: Idle =
        rest && seated
          ? { rest, hips }
          : { swings: [-side * swing(stride), stride.much], ring: [add(ring, lies, 1), flat, this.rings] };
      reach(rig, arm, side, hand, idle, chest, goal, set);
      const to = this.closes(i, arm.closed, (seated || now.ring) && !hand ? SPREAD : now.curls[i]!, this.holds);
      const k = this.fresh ? 1 : 1 - Math.exp(-since * CURLS);
      this.curls[i] = this.curls[i]!.map((all, f) => all.map((v, b) => v + (to[f]![b]! - v) * k));
      this.curl(arm, this.curls[i]!, goal, set);
    }
    if (rest && seated) this.tuck((rest.arms?.apart ?? Infinity) < NARROW, goal, set);
    else if (this.rings > 0.01) this.lift(goal, set);
    this.drape(goal, set);
  }
  /** The skirt goes with the legs. */
  private drape(goal: Posed, set: boolean[]): void {
    for (const { links, follows } of this.rig.chains) {
      if (!follows.length) continue;
      const { bone } = links[0]!;
      let all = 1 - follows.reduce((a, [, share]) => a + share, 0);
      let by = goal.turns[this.rig.bones[bone]!.above ?? bone]!;
      for (const [leg, share] of follows) {
        all += share;
        by = mix(by, goal.turns[leg]!, share / Math.max(all, 1e-6));
      }
      this.hang(goal, bone);
      goal.turns[bone] = by;
      set[bone] = true;
    }
    follow(goal, this.rig, set);
  }
  /** How much each bone of a hand's fingers is curled that would be like
   *  `curls` with nothing in it. It is `closed` this much round a controller. */
  private closes(hand: number, closed: Closed, curls: number[], holds: number): Closed {
    const grip = this.rig.grips[hand];
    const free = !this.held[hand];
    if (grip && "Still" in grip && (free || !full(grip.Still))) return grip.Still.map((v) => [v, v, v]);
    if (grip && "Round" in grip && free) [closed, holds] = [grip.Round, 1];
    return closed.map((most, f) => {
      const curl = clamp(Math.max(curls[f]!, KEEPS[f]! * holds), 0, 1);
      return most.map((v) => curl * (1 + (v - 1) * holds));
    });
  }
  private curl(arm: Arm, curls: Closed, goal: Posed, set: boolean[]): void {
    for (const [i, finger] of arm.fingers.entries()) {
      let by = NONE;
      for (const [k, [bone, axis]] of finger.entries()) {
        by = then(by, about(axis, most(i)[Math.min(k, 2)]! * curls[i]![Math.min(k, 2)]!));
        this.hang(goal, bone);
        goal.turns[bone] = then(goal.turns[arm.hand]!, by);
        set[bone] = true;
      }
    }
  }
  /** A bone is where the one above it has it. */
  private hang(goal: Posed, bone: number): number {
    const { above, at } = this.rig.bones[bone]!;
    goal.at[bone] = point(goal, this.rig, above ?? bone, at);
    return above ?? bone;
  }
  /** Legs, for someone whose hips are here. */
  private stand(
    rest: Rest | null,
    floor: number,
    hips: Point,
    long: number,
    since: number,
    goal: Posed,
    set: boolean[],
  ): void {
    const { rig } = this;
    const body = about(UP, this.yaw);
    for (const [i, leg] of rig.legs.entries()) {
      if (!leg) continue;
      const side = i === 0 ? 1 : -1;
      const hip = rig.bones[leg.upper]!;
      const from = point(goal, rig, hip.above ?? 0, hip.at);
      const ankle = rig.bones[leg.foot]!.at[1];
      const ways: [Point, Point] = [way(rig, leg.upper, leg.lower), way(rig, leg.lower, leg.foot)];
      let to: Point;
      let pole: Point;
      let sole: Turn;
      if (rest) {
        const x = from[0];
        const [thigh, shin] = [length(ways[0]), length(ways[1])];
        const ground = ankle - rest.feet;
        if (rest.lying) {
          // One knee is up a little more than the other.
          const heel = SHIN - rest.feet;
          const down = Math.max(from[1] - heel, 0);
          const long = (thigh + shin) * (i === 0 ? 0.975 : 0.93);
          to = [x, heel, from[2] + Math.sqrt(Math.max(long * long - down * down, 0))];
          [pole, sole] = [[side * 0.05, 1, 0.1], about(ACROSS, (-Math.PI / 2) * 0.85)];
        } else {
          // Thighs along the cushion. Short legs do not reach the floor.
          to = [x, Math.max(ground, from[1] - shin * 0.96), from[2] + thigh * 0.98];
          [pole, sole] = [[side * 0.03, 1, 0.6], NONE];
        }
      } else {
        const first = rig.hips ?? rig.head;
        const [x, , z] = add(hips, turn(body, way(rig, first, leg.foot)), 1);
        const home: Point = [x, ankle - floor, z];
        [to, sole] = this.gait.foot(i as 0 | 1, home, this.yaw, long, since);
        pole = turn(body, [side * 0.08, 0, 1]);
      }
      const bent = bend(ways, AHEAD, from, to, pole);
      place(leg, bent, from, goal, set);
      // A foot that does not get to the ground hangs a little.
      const short = Math.min(length(sub(to, bent.end)) * 8, 1);
      goal.turns[leg.foot] = mix(sole, then(bent.turns[1], about(ACROSS, 0.35)), short);
    }
    follow(goal, rig, set);
  }
  /** The bones of a tail that points back, each with its share of `turns`: of its
   *  root, of the next few and of the rest. */
  private tail([first, next, rest]: readonly [number, number, number]): [number, number][] {
    const { tail } = this.rig;
    if (!tail.length) return [];
    const line = way(this.rig, tail[0]!, tail.at(-1)!);
    if (line[2] > -0.6 * length(line)) return [];
    const near = Math.max(Math.ceil(tail.length / 3), 2);
    let round = 0;
    return tail.map((bone, i) => {
      round += i === 0 ? first : i < near ? next / (near - 1) : rest / (tail.length - near);
      return [bone, round];
    });
  }
  /** A tail that would go through a ring goes over it. */
  private lift(goal: Posed, set: boolean[]): void {
    for (const [bone, up] of this.tail(OVER)) {
      this.hang(goal, bone);
      const to = then(about(UP, this.yaw), about(ACROSS, up));
      goal.turns[bone] = mix(goal.turns[this.rig.bones[bone]!.above ?? bone]!, to, this.rings);
      set[bone] = true;
    }
  }
  /** A tail that would go through the back of the seat goes round to a side. */
  private tuck(narrow: boolean, goal: Posed, set: boolean[]): void {
    for (const [bone, round] of this.tail(narrow ? ROUND_FRONT : ASIDE)) {
      this.hang(goal, bone);
      // Level, however far they lean back.
      goal.turns[bone] = then(about(UP, round), about(ACROSS, -DROOPS));
      set[bone] = true;
    }
  }
  private random(): number {
    let s = this.seed;
    s = (s ^ (s << 13)) >>> 0;
    s = (s ^ (s >>> 17)) >>> 0;
    this.seed = s = (s ^ (s << 5)) >>> 0;
    return s / 4294967295;
  }
  private express(now: Now, since: number, goal: Posed, set: boolean[]): void {
    const { rig } = this;
    this.blink -= since;
    if (this.blink < -SHUTS) this.blink = 1.2 + 4.5 * this.random();
    this.still -= since;
    if (this.still < 0) {
      this.still = 0.4 + 2.6 * this.random();
      this.look = [this.random() - 0.5, this.random() - 0.5];
    }
    const shut = this.blink < 0 ? Math.sin((-this.blink / SHUTS) * Math.PI) : 0;
    this.mouth = this.mouth.map(
      (m, i) => m + (clamp(now.mouth[i]!, 0, 1) - m) * (1 - Math.exp(-since * LIPS)),
    );
    // Expressions come and go, and take the mouth and the lids with them.
    const { expressions, mouth, blink } = rig.face;
    const chosen = now.expression;
    if (chosen !== null && expressions.has(chosen) && !this.worn.has(chosen)) this.worn.set(chosen, 0);
    const free = [1, 1];
    for (const [id, was] of this.worn) {
      const by = Math.min(since * CHANGE, 1);
      const amount = was + clamp((chosen === id ? 1 : 0) - was, -by, by);
      expressions.get(id)!.leaves.forEach((leaves, i) => {
        if (!leaves) free[i] = Math.min(free[i]!, 1 - amount);
      });
      if (amount > 0) this.worn.set(id, amount);
      else this.worn.delete(id);
    }
    this.morphs = rig.models.map((m) => [...m.morphs]);
    const smooth = (t: number) => t * t * (3 - 2 * t);
    const all = [
      ...mouth.map((shift, i) => ({ shift, amount: this.mouth[i]! * free[0]! })),
      ...blink.map((shift) => ({ shift, amount: shut * free[1]! })),
      ...[...this.worn].map(([id, a]) => ({ shift: expressions.get(id)!.shift, amount: smooth(a) })),
    ];
    const turns = new Map<number, Turn>();
    for (const { shift, amount } of all) {
      if (!amount) continue;
      for (const [model, morph, most] of shift.morphs) this.morphs[model]![morph]! += most * amount;
      for (const [bone, most] of shift.turns)
        turns.set(bone, then(turns.get(bone) ?? NONE, mix(NONE, most, amount)));
    }
    const [x, y] = this.look as [number, number];
    const look = then(about(UP, x * SIGHT[0]), about(ACROSS, y * SIGHT[1]));
    for (const eye of rig.sight) turns.set(eye, look);
    // Those above first: a jaw may have a tongue.
    for (const [bone, by] of [...turns].sort((a, b) => a[0] - b[0])) {
      goal.turns[bone] = then(goal.turns[this.hang(goal, bone)]!, by);
      set[bone] = true;
    }
  }
  /** What swings lags behind where the pose would have it. */
  private swing(goal: Posed, stance: Stance, since: number, fresh: boolean): void {
    const { rig } = this;
    const loose = new Map<number, [number, number]>();
    rig.chains.forEach((chain, c) => chain.links.forEach((link, l) => loose.set(link.bone, [c, l])));
    const got = this.gait.got(since);
    const steps = clamp(Math.round(since * RATE), 1, 12);
    const h = since / steps;
    // The body itself is where it is to be, so it can be bumped into.
    const round = rig.capsules.map(
      (c): [Point, Point] => [point(goal, rig, c.bone, c.from), point(goal, rig, c.bone, c.to)],
    );
    const out: Posed = { at: [...goal.at], turns: [...goal.turns] };
    for (let i = 0; i < rig.bones.length; i++) {
      const { above } = rig.bones[i]!;
      if (above === null) continue;
      const swung = then(out.turns[above]!, back(goal.turns[above]!));
      out.at[i] = add(out.at[above]!, turn(swung, sub(goal.at[i]!, goal.at[above]!)), 1);
      out.turns[i] = then(swung, goal.turns[i]!);
      const which = loose.get(i);
      if (!which) continue;
      const [c, l] = which;
      const link = rig.chains[c]!.links[l]!;
      const state = this.swings[c]![l]!;
      const reach = turn(out.turns[i]!, link.reach);
      const chain = rig.chains[c]!;
      const away = chain.out && turn(out.turns[i]!, chain.out);
      const pull = new Pull(chain, out.at[i]!, unit(reach), length(reach), link.clear, round, away, link.thick, stance);
      if (fresh) [state[0], state[1]] = [add(pull.from, pull.goal(), pull.long), [0, 0, 0]];
      else state[0] = add(state[0], got, ALONG);
      for (let k = 0; k < steps; k++) pull.step(state, h);
      out.turns[i] = then(between(pull.along, unit(sub(state[0], pull.from))), out.turns[i]!);
    }
    this.posed = out;
  }
  /** What takes each bone of a model from its rest to where it is, as the
   *  desktop has its axes, from the seat's eyes: three rows for each. */
  bones(model: number, out: Float32Array): void {
    const m = this.rig.models[model]!;
    const { rig } = this;
    // One's own head and neck are all in one place under the collar: nobody
    // sees past their chin there.
    const last = rig.trunk.at(-1);
    const above = last !== undefined && rig.bones[last]!.at[1] > rig.bones[rig.chest]!.at[1];
    const neck = above ? last : null;
    const under = flip(this.posed.at[neck ?? rig.head]!);
    for (let i = 0; i < m.bones.length; i++) {
      const [bone, rest] = [m.bones[i]!, m.model.bones[i]!.at];
      if (this.own && (rig.crown[bone] || bone === neck)) {
        out.fill(0, i * 12, i * 12 + 12);
        for (let k = 0; k < 3; k++) out[i * 12 + k * 4 + 3] = under[k]!;
        continue;
      }
      const [x, y, z, w] = this.posed.turns[bone]!;
      const at = sub(this.posed.at[bone]!, turn([x, y, z, w], sub(rest, m.moved)));
      const o = i * 12;
      out[o] = -(1 - 2 * (y * y + z * z));
      out[o + 1] = -2 * (x * y - z * w);
      out[o + 2] = -2 * (x * z + y * w);
      out[o + 3] = -at[0];
      out[o + 4] = 2 * (x * y + z * w);
      out[o + 5] = 1 - 2 * (x * x + z * z);
      out[o + 6] = 2 * (y * z - x * w);
      out[o + 7] = at[1];
      out[o + 8] = -2 * (x * z - y * w);
      out[o + 9] = -2 * (y * z + x * w);
      out[o + 10] = -(1 - 2 * (x * x + y * y));
      out[o + 11] = -at[2];
    }
  }
  /** The same for the model of the controllers. One that is in no hand is
   *  nowhere to be seen. */
  controllers(out: Float32Array): void {
    out.fill(0, 0, 24);
    for (const [i, held] of this.held.entries()) {
      if (!held) continue;
      const axis = (v: Point) => scale(flip(turn(held.turn, v)), held.size);
      const all = [axis(ACROSS), axis(UP), axis(AHEAD), flip(held.at)];
      for (let k = 0; k < 12; k++) out[i * 12 + k] = all[k % 4]![Math.trunc(k / 4)]!;
    }
  }
  /** The lowest and highest corners of some of their models, as the desktop
   *  has its axes. */
  bounds(from: number, to: number): [Point, Point] {
    return this.reach(from, to, () => true);
  }
  /** The same of their head, with what they have on it. */
  head(): [Point, Point] {
    return this.reach(0, this.rig.models.length, (bone) => this.rig.crown[bone]!);
  }
  /** And of what hangs on some of the rig's bones. */
  private reach(from: number, to: number, counts: (bone: number) => boolean): [Point, Point] {
    const low: Point = [Infinity, Infinity, Infinity];
    const high: Point = [-Infinity, -Infinity, -Infinity];
    for (let m = from; m < to; m++) {
      const { model, bones } = this.rig.models[m]!;
      const rows = new Float32Array(model.bones.length * 12);
      this.bones(m, rows);
      for (const { corners, rest } of model.parts)
        for (let i = 0; i * CORNER < corners.length; i++) {
          // The bone that has the most of it says where it is.
          let most = 0;
          for (let k = 1; k < 4; k++)
            if (rest[i * REST + 12 + k]! >= rest[i * REST + 12 + most]!) most = k;
          const bone = rest[i * REST + 8 + most]!;
          if (!counts(bones[bone]!)) continue;
          const b = bone * 12;
          for (let k = 0; k < 3; k++) {
            const o = b + k * 4;
            const c = i * CORNER;
            const v =
              rows[o]! * corners[c]! + rows[o + 1]! * corners[c + 1]! + rows[o + 2]! * corners[c + 2]! + rows[o + 3]!;
            low[k] = Math.min(low[k]!, v);
            high[k] = Math.max(high[k]!, v);
          }
        }
    }
    return [low, high];
  }
  /** Between their eyes, as the desktop has its axes. */
  eyes(): Matrix {
    const { rig, posed } = this;
    const at = flip(point(posed, rig, rig.head, rig.eyes));
    const axis = (v: Point) => flip(turn(posed.turns[rig.head]!, v));
    const [x, y, z] = [axis([-1, 0, 0]), axis(UP), axis([0, 0, -1])];
    return [0, 1, 2].map((i) => [x[i], y[i], z[i], at[i]]) as Matrix;
  }
}
/** Where the hips and the head of someone who sits are: the hips stay on the
 *  seat, and the head goes where `moved` takes it from leaning back, as far as
 *  their back lets it. */
function seat(
  rest: Rest,
  long: number,
  thigh: number,
  [below, behind]: [number, number],
  moved: Point,
): [Point, Point] {
  const [up, off] = backOf(rest);
  // Of one who lies flat, only their back is on something.
  const along = (below - Math.sin(rest.lean) * behind) / Math.max(Math.cos(rest.lean), 0.05);
  const hips = add(add(corner(rest), off, behind), up, clamp(along, -below, below));
  // Knees come over the edge. Whoever is too short for that slides ahead, and
  // leans back farther.
  let { lean } = rest;
  if (!rest.lying) {
    const slides = clamp(rest.front + SHIN - hips[2] - thigh, 0, long * 0.6);
    hips[2] += slides;
    lean = Math.asin(Math.min(Math.sin(lean) + slides / long, 0.95));
  }
  const line = add([0, Math.cos(lean) * long, -Math.sin(lean) * long], moved, 1);
  const back = clamp(Math.atan2(-line[2], line[1]), -BOWS[0], lean);
  const aside = clamp(Math.atan2(line[0], Math.hypot(line[1], line[2])), -BOWS[1], BOWS[1]);
  const far = clamp(length(line), long * SLUMPS, long);
  const flat = Math.cos(aside);
  return [hips, add(hips, [Math.sin(aside), Math.cos(back) * flat, -Math.sin(back) * flat], far)];
}
/** What of a figure says where its eyes are, before it is anywhere. */
export interface Build {
  /** How large it is for someone as tall as people are. */
  small: number;
  /** How long the back and the thighs are, how thick what they sit on and lean
   *  on is, and how far the eyes are from the head's own place. Without hips it
   *  has its eyes where the seat does. */
  sits: { long: number; thigh: number; thick: [number, number]; eyes: Point } | null;
}
/** Where the eyes are, from the seat's, of whoever looks ahead there. */
function eyesOf({ small, sits }: Build, rest: Rest): Point {
  if (!sits) return [0, 0, 0];
  // Their head is where it is as they lean back, but upright.
  const leant = turn(about(ACROSS, -rest.lean), sits.eyes);
  const moved = scale(sub(leant, sits.eyes), small);
  const [, head] = seat(rest, sits.long, sits.thigh, sits.thick, moved);
  return add(head, sits.eyes, 1);
}
/** The same as the desktop has its axes. */
export const eyesIn = (build: Build, rest: Rest): Point => flip(eyesOf(build, rest));
/** Where the hips of our own are, whose head has to be where ours is: they stay
 *  where the seat has them as far as their back lets them. Whoever is lower than
 *  that slides ahead, and whoever bends over far enough is behind it. */
function slouch(rest: Rest, long: number, thigh: number, [below, behind]: [number, number], head: Point): Point {
  const up = below - rest.cushion;
  const back = behind - rest.back;
  const home = rest.lying ? back : Math.max(back, rest.front + SHIN - thigh);
  const slides = (k: number) => Math.sqrt(Math.max((long * k) ** 2 - (head[1] - up) ** 2, 0));
  const [least, most] = [slides(SLUMPS), slides(1)];
  let ahead = home - head[2];
  ahead = ahead < 0 ? Math.max(least + 2 * ahead, Math.max(ahead, -least)) : Math.max(ahead, least);
  return [0, up, Math.max(head[2] + clamp(ahead, -most, most), back)];
}
function place(leg: Leg, bent: Bent, from: Point, goal: Posed, set: boolean[]): void {
  [goal.at[leg.upper], goal.at[leg.lower], goal.at[leg.foot]] = [from, bent.joint, bent.end];
  set[leg.upper] = set[leg.lower] = set[leg.foot] = true;
  [goal.turns[leg.upper], goal.turns[leg.lower]] = bent.turns;
}
/** What an arm does that has no hand to reach for: it swings this far ahead for
 *  so much of a walk, or lies on the seat's or on the legs of someone with hips
 *  here. */
type Idle = { swings: [number, number]; ring: [Point, Turn, number] } | { rest: Rest; hips: Point };
/** An arm toward its hand, or to where it rests. */
function reach(
  rig: Rig,
  arm: Arm,
  side: number,
  hand: [Point, Turn] | null,
  idle: Idle,
  chest: Turn,
  goal: Posed,
  set: boolean[],
): void {
  const ways: [Point, Point] = [way(rig, arm.upper, arm.lower), way(rig, arm.lower, arm.hand)];
  const long = length(ways[0]) + length(ways[1]);
  let from = goal.at[arm.upper]!;
  let to: Point;
  if (hand) to = hand[0];
  else if ("swings" in idle) {
    // Bent a little as it comes forward, and hardly as it goes back.
    const [ahead, much] = idle.swings;
    const by = turn(chest, unit([side * 0.22, -1, 0.1 + 0.04 * much + ARMS * ahead]));
    const hangs = add(from, by, long * (0.96 - 0.03 * much - 0.09 * Math.max(ahead, 0)));
    to = lerp(hangs, idle.ring[0], idle.ring[2]);
  } else {
    const { rest, hips } = idle;
    const { arms } = rest;
    if (arms && from[2] + long * 0.6 < arms.front + 0.1)
      to = [
        side * (arms.apart + arms.wide / 2),
        LIES - arms.top,
        Math.min(from[2] + long * 0.55, arms.front - 0.03),
      ];
    else if (rest.lean > FLAT)
      // Beside whoever lies flat.
      to = [side * (0.16 + rig.back), LIES - rest.cushion, from[2] + long * 0.8];
    else {
      // On the thighs, as far down those as is easy.
      const leg = rig.legs[side < 0 ? 1 : 0];
      const hip = leg ? goal.at[leg.upper]! : add(hips, [side * 0.12, 0, 0], 1);
      const knee = leg ? goal.at[leg.lower]! : add(hips, [side * 0.12, 0, long * 0.5], 1);
      const along = sub(knee, hip);
      const over = add(hip, UP, rig.thigh + LIES);
      // Where the thigh leaves what the arm reaches.
      const off = sub(over, from);
      const [a, b] = [Math.max(dot(along, along), 1e-6), dot(along, off)];
      const c = dot(off, off) - (long * 0.93) ** 2;
      const far = (Math.sqrt(Math.max(b * b - a * c, 0)) - b) / a;
      to = add(over, along, clamp(far, 0, 0.85));
    }
  }
  if (arm.shoulder !== null) {
    const rest = turn(chest, unit(ways[0]));
    const shrug = mix(NONE, between(rest, unit(sub(to, from))), SHRUG);
    goal.turns[arm.shoulder] = then(shrug, goal.turns[arm.shoulder]!);
    set[arm.shoulder] = true;
    from = point(goal, rig, arm.shoulder, rig.bones[arm.upper]!.at);
  }
  const pole = turn(chest, [side * ELBOW[0], ELBOW[1], ELBOW[2]]);
  const bent = bend(ways, [0, 0, -1], from, to, pole);
  [goal.at[arm.upper], goal.at[arm.lower], goal.at[arm.hand]] = [from, bent.joint, bent.end];
  set[arm.upper] = set[arm.lower] = set[arm.hand] = true;
  const [upper, lower] = bent.turns;
  goal.turns[arm.upper] = upper;
  // The forearm goes half the way round with the hand.
  let turned = lower;
  if (hand) turned = hand[1];
  else if ("swings" in idle) turned = mix(lower, then(idle.ring[1], back(arm.palm)), idle.ring[2]);
  // Flat on what it lies on.
  else turned = then(frame([-side * 0.15, 0, 1], DOWN), back(arm.palm));
  const round = twist(then(back(lower), turned), unit(ways[1]));
  goal.turns[arm.lower] = then(lower, mix(NONE, round, 0.5));
  goal.turns[arm.hand] = turned;
  follow(goal, rig, set);
}
/** What acts on the end of one bone in a chain. */
class Pull {
  constructor(
    private chain: Chain,
    readonly from: Point,
    readonly along: Point,
    readonly long: number,
    private clear: number[],
    private round: [Point, Point][],
    private out: Point | null,
    private thick: number,
    private stance: Stance,
  ) {}
  goal(): Point {
    return unit(lerp(this.along, DOWN, this.chain.gravity));
  }
  step(state: [Point, Point], h: number): void {
    let [at, speed] = state;
    const { chain, from } = this;
    const [limp, firm] = SWINGS;
    const w = TAU * (limp + (firm - limp) * chain.stiffness);
    speed = add(speed, sub(add(from, this.goal(), this.long), at), w * w * h);
    speed = scale(speed, 1 / (1 + 2 * Math.max(chain.drag, 0.05) * w * h));
    const before = at;
    at = add(at, speed, h);
    for (let i = 0; i < this.round.length; i++) {
      const on = nearest(at, ...this.round[i]!);
      const off = sub(at, on);
      const clear = this.clear[i]!;
      if (length(off) >= clear) continue;
      if (this.out) {
        const along = dot(off, this.out);
        at = add(at, this.out, Math.sqrt(clear ** 2 - dot(off, off) + along ** 2) - along);
      } else at = add(on, unit(off), clear);
    }
    const { stance, thick } = this;
    if (stance === "Shown") at = [...at];
    else if ("Seated" in stance) at = keep(stance.Seated, at, thick);
    else at = [at[0], Math.max(at[1], thick - stance.Standing.floor), at[2]];
    let along = unit(sub(at, from));
    const angle = Math.acos(clamp(dot(along, this.along), -1, 1));
    if (angle > chain.limit) {
      const part = mix(NONE, between(this.along, along), chain.limit / angle);
      along = turn(part, this.along);
    }
    at = add(from, along, this.long);
    // What stopped it takes its speed too, but not more than it had.
    if (h > 0) {
      const moved = scale(sub(at, before), 1 / h);
      const most = length(speed);
      speed = length(moved) > most ? scale(unit(moved), most) : moved;
    }
    [state[0], state[1]] = [at, speed];
  }
}
