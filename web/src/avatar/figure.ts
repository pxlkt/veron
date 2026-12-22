//! src/avatar/figure.rs: someone in their avatar, as they are at this moment.
//! The head goes where theirs is, the hands reach for theirs, and the rest
//! follows from the seat they are in, or from how they walk.
//!
//! All of it is worked out as the model has its axes, y up and facing +z,
//! from where the seat's eyes are.
import { type Matrix, type Point, Pose, TAU, clamp, dot, wrap } from "../ui/geom.ts";
import { Gait, round, swing } from "./gait.ts";
import { CORNER, REST } from "./model.ts";
import { type Arm, type Chain, type Leg, type Rig, way } from "./rig.ts";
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
export type Stance = "Shown" | { Standing: { floor: number } } | { Seated: Rest };
export interface Rest {
  /** How far down the cushion is. */
  cushion: number;
  /** How far ahead the hips are when they sit as they should. */
  hips: number;
  /** How far down the floor is, or what the legs lie on. */
  feet: number;
  /** The legs lie along it. */
  lying: boolean;
}
export type Curls = [number[], number[]];
/** What is known of them now. */
export interface Now {
  head: Matrix;
  hands: [Matrix | null, Matrix | null];
  /** How far each finger is curled, from the thumb on. */
  curls: Curls;
  stance: Stance;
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
const TALL = 1.5;
const WRIST = [0.12, 0.03] as const;
const ELBOW: Point = [0.35, -0.8, -0.45];
const SHRUG = 0.14;
const FOLLOW = [0.22, 0.55] as const;
export const RELAXED = [0.15, 0.2, 0.25, 0.3, 0.35];
const CURL = [1.25, 1.6, 1.1];
const THUMB = [0.35, 0.5, 0.8];
const ROUND = 0.7;
const TWIST = 0.13;
const ARMS = 0.42;
const RISE = 0.45;
const LEGS = 0.7;
const ASIDE = [1.3, 1.2] as const;
const RATE = 120;
const SWINGS = [0.9, 6] as const;
const ALONG = 0.8;
const JUMP = 0.7;
const SHUT = 0.16;
const SIGHT = [0.16, 0.1] as const;
const CHANGE = 7;
const LIPS = 22;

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
    let ground = -Infinity;
    if (now.stance !== "Shown") {
      if ("Standing" in now.stance) ground = -now.stance.Standing.floor;
      else ground = now.stance.Seated.lying ? -now.stance.Seated.cushion : -now.stance.Seated.feet;
    }
    this.swing(goal, ground, since, this.fresh || far);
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
      this.curl(arm, RELAXED, goal, set);
    }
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
    const eyes: Point = [...here];
    const small = clamp(rig.eyes[1] / TALL, 0.2, 1);
    const toEyes = sub(rig.eyes, at(rig.head));
    const rest = "Seated" in stance ? stance.Seated : null;
    const floor = "Standing" in stance ? stance.Standing.floor : 0;
    // Whoever is shorter than the seat's eyes are high sits lower.
    if (!rest) eyes[1] = (eyes[1] + floor) * Math.min(rig.eyes[1] / TALL, 1) - floor;
    else if (rig.hips !== null) {
      const high = rig.eyes[1] - at(rig.hips)[1] + rig.seat;
      eyes[1] -= Math.max(rest.cushion - high, 0);
    }
    let legs = 0;
    for (const l of rig.legs)
      if (l) legs = Math.max(legs, length(way(rig, l.upper, l.lower)) + length(way(rig, l.lower, l.foot)));
    const long = Math.max(legs || rig.eyes[1] * LEGS, 0.05);
    if (rest) this.gait.stop();
    else this.gait.go(eyes, this.yaw, long, legs > 0, since);
    const stride = this.gait.now;
    eyes[1] += stride.up;
    const head = sub(eyes, turn(look, toEyes));
    // They face where the head does, seen from above. Of one that looks
    // straight up or down, its top says where.
    const [nose, top] = [turn(look, AHEAD), turn(look, UP)];
    const facing = add(nose, top, -nose[1]);
    let yaw = Math.atan2(facing[0], facing[2]);
    yaw += round(stride, yaw);
    const seated = rest !== null && rig.hips !== null;
    if (seated) this.yaw = 0;
    else if (rig.hips === null || this.fresh) this.yaw = yaw;
    else {
      const off = wrap(yaw - this.yaw);
      const past = off - clamp(off, -ROUND, ROUND);
      this.yaw += past + (off - past) * (1 - Math.exp(-since * (1.5 + 5 * stride.much)));
    }
    const body = about(UP, this.yaw);

    // The trunk goes from the hips to the head in a line.
    const first = rig.trunk[0] ?? rig.head;
    const spine = way(rig, first, rig.head);
    const torso = length(spine);
    const under = sub(head, turn(body, spine));
    let hips = under;
    if (rig.hips !== null && rest) hips = seat(head, torso, rest, rig.seat);
    else if (rig.hips !== null) {
      // Crouched as low as they go, they lean.
      const y = Math.max(under[1], rig.seat - floor);
      const lean = y > under[1] ? Math.sqrt(Math.max(torso * torso - (head[1] - y) ** 2, 0)) : 0;
      const [x, , z] = add(under, turn(body, AHEAD), -lean);
      hips = [x, y, z];
    }
    // Feet belong under where the hips would be without a step in them.
    const still = hips;
    hips = add(add(hips, stride.lean, -1), turn(body, ACROSS), stride.sway);
    const line = sub(head, hips);
    const trunk = rig.trunk.length
      ? then(between(unit(turn(body, spine)), unit(line)), body)
      : look;
    const stretch = torso > 1e-3 ? length(line) / torso : 1;
    const turned = then(back(trunk), look);
    for (const b of rig.trunk) {
      const share = b === rig.chest ? FOLLOW[0] : at(b)[1] > at(rig.chest)[1] ? FOLLOW[1] : 0;
      goal.at[b] = add(hips, turn(trunk, way(rig, first, b)), stretch);
      goal.turns[b] = then(trunk, mix(NONE, turned, share));
      if (stride.much > 0) {
        const by = b === rig.hips ? -swing(stride) : share > 0 ? swing(stride) : 0;
        goal.turns[b] = then(about(UP, by * TWIST), goal.turns[b]!);
      }
      set[b] = true;
    }
    goal.at[rig.head] = head;
    goal.turns[rig.head] = look;
    set[rig.head] = true;
    follow(goal, rig, set);

    const chest = goal.turns[rig.chest]!;
    for (const [i, arm] of rig.arms.entries()) {
      if (!arm) continue;
      const side = i === 0 ? 1 : -1;
      let hand: [Point, Turn] | null = null;
      if (now.hands[i]) {
        const [at, turned] = placed(now.hands[i]!);
        const [ahead, over] = WRIST;
        const wrist = add(add(at, turn(turned, AHEAD), -ahead), turn(turned, UP), -over);
        // The fingers go where the laser does, and the palms face each other.
        const palm = frame(turn(turned, AHEAD), turn(turned, [-side, 0, 0]));
        hand = [add(eyes, sub(wrist, here), small), then(palm, back(arm.palm))];
      }
      // They hang, and swing against the legs.
      const swings: [number, number] | null = seated ? null : [-side * swing(stride), stride.much];
      reach(rig, arm, side, hand, hips, line, swings, chest, goal, set);
      this.curl(arm, rig.grips[i] ?? now.curls[i]!, goal, set);
    }
    this.stand(rest, floor, still, long, since, goal, set);
    if (seated) this.tuck(goal, set);
  }
  private curl(arm: Arm, curls: number[], goal: Posed, set: boolean[]): void {
    for (const [i, finger] of arm.fingers.entries()) {
      const most = i === 0 ? THUMB : CURL;
      let by = NONE;
      for (const [k, [bone, axis]] of finger.entries()) {
        by = then(by, about(axis, most[Math.min(k, 2)]! * clamp(curls[i]!, 0, 1)));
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
        const x = from[0] + side * 0.03;
        const [thigh, shin] = [length(ways[0]), length(ways[1])];
        const ground = ankle - rest.feet;
        if (rest.lying) {
          to = [x, ground, from[2] + (thigh + shin) * 0.97];
          [pole, sole] = [[side * 0.12, 1, 0.1], about(ACROSS, (-Math.PI / 2) * 0.85)];
        } else {
          // Thighs along the cushion. Short legs do not reach the floor.
          to = [x, Math.max(ground, from[1] - shin * 0.96), from[2] + thigh * 0.98];
          [pole, sole] = [[side * 0.1, 1, 0.6], NONE];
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
  /** A tail that would go through the back of the seat goes round to a side. */
  private tuck(goal: Posed, set: boolean[]): void {
    const { tail } = this.rig;
    if (!tail.length) return;
    const line = way(this.rig, tail[0]!, tail.at(-1)!);
    if (line[2] > -0.6 * length(line)) return;
    const rest = Math.max(tail.length, 2) - 1;
    let by = goal.turns[tail[0]!]!;
    for (const [i, bone] of tail.entries()) {
      by = then(by, about(UP, i === 0 ? ASIDE[0] : ASIDE[1] / rest));
      this.hang(goal, bone);
      goal.turns[bone] = by;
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
    if (this.blink < -SHUT) this.blink = 1.2 + 4.5 * this.random();
    this.still -= since;
    if (this.still < 0) {
      this.still = 0.4 + 2.6 * this.random();
      this.look = [this.random() - 0.5, this.random() - 0.5];
    }
    const shut = this.blink < 0 ? Math.sin((-this.blink / SHUT) * Math.PI) : 0;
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
  private swing(goal: Posed, ground: number, since: number, fresh: boolean): void {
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
      const pull = new Pull(rig.chains[c]!, out.at[i]!, unit(reach), length(reach), link.clear, round, ground);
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
    for (let i = 0; i < m.bones.length; i++) {
      const [bone, rest] = [m.bones[i]!, m.model.bones[i]!.at];
      const [x, y, z, w] = this.posed.turns[bone]!;
      const at = sub(this.posed.at[bone]!, turn([x, y, z, w], rest));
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
  /** The lowest and highest corners of some of their models, as the desktop
   *  has its axes. */
  bounds(from: number, to: number): [Point, Point] {
    const low: Point = [Infinity, Infinity, Infinity];
    const high: Point = [-Infinity, -Infinity, -Infinity];
    for (let m = from; m < to; m++) {
      const { model } = this.rig.models[m]!;
      const rows = new Float32Array(model.bones.length * 12);
      this.bones(m, rows);
      for (const { corners, rest } of model.parts)
        for (let i = 0; i * CORNER < corners.length; i++) {
          // The bone that has the most of it says where it is.
          let most = 0;
          for (let k = 1; k < 4; k++)
            if (rest[i * REST + 12 + k]! >= rest[i * REST + 12 + most]!) most = k;
          const b = rest[i * REST + 8 + most]! * 12;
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
/** Where the hips of someone who sits are, so that their back is as long as
 *  it is: on the cushion, as near as can be to where they belong. */
function seat(head: Point, long: number, rest: Rest, thick: number): Point {
  const y = thick - rest.cushion;
  const up = head[1] - y;
  const x = clamp(head[0], -0.12, 0.12);
  const aside = head[0] - x;
  const flat = long * long - up * up - aside * aside;
  if (up > 0 && flat < 0) {
    // They get up a little.
    const up = Math.sqrt(Math.max(long * long - aside * aside, 0));
    return [x, Math.max(head[1] - up, y), head[2]];
  }
  const off = Math.sqrt(Math.max(flat, 0));
  const [front, behind] = [head[2] + off, head[2] - off];
  const near = (z: number) => Math.abs(z - rest.hips);
  return [x, y, near(front) < near(behind) || rest.lying ? front : behind];
}
function place(leg: Leg, bent: Bent, from: Point, goal: Posed, set: boolean[]): void {
  [goal.at[leg.upper], goal.at[leg.lower], goal.at[leg.foot]] = [from, bent.joint, bent.end];
  set[leg.upper] = set[leg.lower] = set[leg.foot] = true;
  [goal.turns[leg.upper], goal.turns[leg.lower]] = bent.turns;
}
/** An arm toward its hand, or to where it rests. */
function reach(
  rig: Rig,
  arm: Arm,
  side: number,
  hand: [Point, Turn] | null,
  hips: Point,
  line: Point,
  swings: [number, number] | null,
  chest: Turn,
  goal: Posed,
  set: boolean[],
): void {
  const ways: [Point, Point] = [way(rig, arm.upper, arm.lower), way(rig, arm.lower, arm.hand)];
  const long = length(ways[0]) + length(ways[1]);
  let from = goal.at[arm.upper]!;
  let to: Point;
  if (hand) to = hand[0];
  else if (swings) {
    // Bent a little as it comes forward, and hardly as it goes back.
    const [ahead, much] = swings;
    const by = turn(chest, unit([side * 0.22, -1, 0.1 + 0.04 * much + ARMS * ahead]));
    to = add(from, by, long * (0.96 - 0.03 * much - 0.09 * Math.max(ahead, 0)));
  } else {
    // On the thighs, or beside them if those lie flat.
    const by = (-dot(AHEAD, unit(line)) * 0.6) / Math.max(length(line), 0.1);
    const on = add(hips, unit(add(AHEAD, line, by)), long * 0.55);
    to = [on[0] + side * 0.15, on[1] + rig.seat * 0.3, on[2]];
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
  const turned = hand ? hand[1] : lower;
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
    private ground: number,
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
      if (length(off) < this.clear[i]!) at = add(on, unit(off), this.clear[i]!);
    }
    at = [at[0], Math.max(at[1], this.ground), at[2]];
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
