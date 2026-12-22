//! src/avatar/rig.rs: an avatar as it is dressed now, the bones of its body
//! and of all that is worn as one skeleton.
import { type Point, clamp, cross, toRadians } from "../ui/geom.ts";
import { STANDS } from "../ui/walk.ts";
import {
  type Capsule,
  type Change,
  FINGERS,
  type Folder,
  type Item,
  type Limbs,
  type Look,
  type Spring,
  seen,
} from "./folder.ts";
import { type Closed, MOVES, SHUT, closed, joints, lift, moved, surface, whole, wrist } from "./hold.ts";
import { BONES, type Bone, CORNER, type Model } from "./model.ts";
import {
  ACROSS,
  NONE,
  type Turn,
  UP,
  about,
  add,
  back,
  frame,
  length,
  nearest,
  scale,
  sub,
  then,
  turn,
  unit,
} from "./turn.ts";

export interface Rig {
  bones: Bone[];
  /** The body, then what is worn. */
  models: Worn[];
  eyes: Point;
  /** How far the body goes on over its eyes. */
  top: number;
  head: number;
  /** Which bones are the head and what goes with it. */
  crown: boolean[];
  /** The same for all of them above the waist, arms and all. */
  near: boolean[];
  /** From the hips up to the neck, those of them there are. */
  trunk: number[];
  hips: number | null;
  chest: number;
  sight: number[];
  arms: [Arm | null, Arm | null];
  legs: [Leg | null, Leg | null];
  tail: number[];
  chains: Chain[];
  capsules: Round[];
  face: Face;
  /** How thick they are to sit on, and to lie on. */
  seat: number;
  back: number;
  /** How far the top of a thigh is from its middle. */
  thigh: number;
  /** How the fingers of each hand hold something they have on. */
  grips: [Grip | null, Grip | null];
}
/** Fingers are curled like this, whatever they do, or they close round it this
 *  far, and no further. */
export type Grip = { Still: number[] } | { Round: Closed };
/** People's eyes are about this high. Someone in a smaller body reaches less
 *  far with it. */
export const TALL = STANDS;
/** How large someone is whose eyes are this high, for one as tall as people
 *  are: mostly smaller. */
export const small = (eyes: Point): number => clamp(eyes[1] / TALL, 0.2, 2.5);
/** A hand that is closed like this has something in it, which it puts away for
 *  a controller. A glove is only on it. */
export const full = (grip?: number[] | null): boolean => !!grip?.some((v) => v > 0);
export interface Worn {
  model: Model;
  /** Its bones' places in the rig. */
  bones: number[];
  /** How each of its parts looks. */
  looks: Look[];
  /** What its morphs are while nothing else happens. */
  morphs: number[];
  /** Whether it is in the left hand, and in the right. */
  held: [boolean, boolean];
  /** How far it is from where it was made, to lie in the palm. */
  moved: Point;
}
export interface Arm {
  shoulder: number | null;
  upper: number;
  lower: number;
  hand: number;
  /** Bones from the root to the tip, and what each curls round. */
  fingers: [number, Point][][];
  /** The hand at rest: y along it, x out of the palm. */
  palm: Turn;
  /** How far it goes along it to where the fingers begin, and out of it to
   *  where a controller's handle is. */
  reach: [number, number];
  /** How far they close round that. */
  closed: Closed;
}
export interface Leg {
  upper: number;
  lower: number;
  foot: number;
}
export interface Chain {
  links: Link[];
  stiffness: number;
  drag: number;
  gravity: number;
  limit: number;
  /** Bones it turns with, and how much. What does is cloth round them, and they
   *  push it this way: never aside, or it would fall between two legs. */
  follows: [number, number][];
  out: Point | null;
}
interface Link {
  bone: number;
  /** From the bone to the next, at rest. */
  reach: Point;
  /** How near to each capsule its end comes. */
  clear: number[];
  /** How thick what hangs on it is. */
  thick: number;
}
export interface Round {
  bone: number;
  from: Point;
  to: Point;
  radius: number;
  /** It pushes away what is in it at rest too. */
  firm: boolean;
}
export interface Shift {
  /** By model and morph. */
  morphs: [number, number, number][];
  turns: [number, Turn][];
}
export interface Face {
  /** Open, wide and round. */
  mouth: Shift[];
  blink: Shift[];
  /** By id, with whether each leaves the mouth and the blinking alone. */
  expressions: Map<string, { shift: Shift; leaves: [boolean, boolean] }>;
}
/** How wide a body is to sit on that does not say. */
const SEAT = 0.09;

/** `models` has the body's and that of each thing worn. */
export function rigOf(folder: Folder, models: Map<string, Model>, worn: string[], controllers: Model): Rig {
  const items = seen(folder, worn);
  const bones: Bone[] = [];
  const names = new Map<string, number>();
  const bodies: Worn[] = [];
  // What is worn can change how the body's own materials look.
  const changed: Record<string, Look> = Object.assign({}, ...items.map((i) => i.looks));
  const files = [
    { file: folder.model, looks: folder.looks, grip: {} as Item["grip"] },
    ...items.flatMap((i) => (i.model ? [{ file: i.model, looks: i.looks, grip: i.grip }] : [])),
  ];
  for (const { file, looks, grip } of files) {
    const model = models.get(file);
    if (!model) throw new Error(`${file} is not there`);
    const own: number[] = [];
    for (const b of model.bones) {
      let at = names.get(b.name);
      if (at === undefined) {
        at = bones.length;
        names.set(b.name, at);
        bones.push({ ...b, above: b.above === null ? null : own[b.above]! });
      }
      own.push(at);
    }
    bodies.push({
      model,
      bones: own,
      looks: model.parts.map(({ material }) => {
        const look = changed[material] ?? looks[material] ?? folder.looks[material];
        if (!look) throw new Error(`looks says nothing of ${material} in ${file}`);
        return look;
      }),
      morphs: model.morphs.map(() => 0),
      held: [full(grip.left), full(grip.right)],
      moved: [0, 0, 0],
    });
  }
  if (bones.length > BONES) throw new Error("too many bones, dressed like this");
  for (const [name, by] of items.flatMap((i) => Object.entries(i.morphs)))
    for (const b of bodies)
      b.model.morphs.forEach((m, i) => {
        if (m === name) b.morphs[i] = by;
      });

  const get = (name: string): number => {
    const bone = names.get(name);
    if (bone === undefined) throw new Error(`there is no bone ${name}`);
    return bone;
  };
  const maybe = (name?: string | null) => (name == null ? null : get(name));
  const s = folder.skeleton;
  const [head, hips, own, neck] = [get(s.head), maybe(s.hips), maybe(s.chest), maybe(s.neck)];
  const trunk = [hips, ...s.spine.map(get), own].filter((b) => b !== null);
  const chest = own ?? trunk.at(-1) ?? head;
  if (neck !== null) trunk.push(neck);
  // The body's are only near to what it is. Those of what is worn are there to
  // be firm.
  const round = (firm: boolean) => (c: Capsule) => ({ ...c, bone: get(c.bone), firm });
  const capsules: Round[] = [
    ...folder.shape.map(round(false)),
    ...items.flatMap((i) => i.shape).map(round(true)),
  ];
  const under = capsules.find((c) => c.bone === hips);
  const thick = (i: 1 | 2) =>
    under
      ? bones[under.bone]!.at[i] - (Math.min(under.from[i], under.to[i]) - under.radius)
      : SEAT;
  const shift = (c: Change): Shift => shiftOf(c, bodies, get);
  const { mouth, blink, expressions } = folder.face;
  const springs = [...folder.springs, ...items.flatMap((i) => i.springs)];
  const arm = (l: Limbs) => armOf(l, bones, maybe);
  const leg = (l: Limbs): Leg | null => {
    const [upper, lower, foot] = [maybe(l.upper_leg), maybe(l.lower_leg), maybe(l.foot)];
    return upper === null || lower === null || foot === null ? null : { upper, lower, foot };
  };
  const arms: [Arm | null, Arm | null] = [arm(s.left), arm(s.right)];
  const gripOf = (hand: 0 | 1): Grip | null => {
    const arm = arms[hand];
    const round = arm && holds(arm, hand, small(folder.eyes), bones, bodies, controllers);
    if (round) return { Round: round };
    const side = hand === 0 ? "left" : "right";
    const still = items.findLast((i) => i.grip[side])?.grip[side];
    return still ? { Still: still } : null;
  };
  const grips: Rig["grips"] = [gripOf(0), gripOf(1)];
  // Things worn over each other can hang from the same bones: the first counts.
  const roots = new Set<string>();
  const chains = springs
    .filter(({ bones: [root] }) => !roots.has(root!) && roots.add(root!))
    .map((s) => chainOf(s, bones, get, capsules, arms));
  let top = folder.eyes[1];
  for (const { corners } of bodies[0]!.model.parts)
    for (let i = 1; i < corners.length; i += CORNER) top = Math.max(top, corners[i]!);
  const below = (roots: number[]) => {
    const all: boolean[] = [];
    for (const [i, b] of bones.entries()) all.push(roots.includes(i) || (b.above !== null && all[b.above]!));
    return all;
  };
  const crown = below([head]);
  const waist = trunk[1];
  const both = arms.flatMap((arm) => (arm ? [arm.shoulder ?? arm.upper] : []));
  return {
    crown,
    near: below(waist === undefined ? both : [waist]),
    bones,
    models: bodies,
    eyes: folder.eyes,
    top: top - folder.eyes[1],
    head,
    trunk,
    hips,
    chest,
    sight: s.eyes.map(get),
    arms,
    legs: [leg(s.left), leg(s.right)],
    tail: s.tail.map(get),
    chains,
    capsules,
    face: {
      mouth: [mouth.open, mouth.wide, mouth.round].map(shift),
      blink: [blink.left, blink.right].map(shift),
      expressions: new Map(
        expressions.map((e) => {
          const leaves: [boolean, boolean] = [!e.covers.includes("mouth"), !e.covers.includes("blink")];
          return [e.id, { shift: shift(e), leaves }];
        }),
      ),
    },
    seat: thick(1),
    back: thick(2),
    thigh: capsules.find((c) => c.bone === maybe(s.left.upper_leg))?.radius ?? thick(1) * 0.5,
    grips,
  };
}
/** From one bone to another, at rest. */
export const way = (rig: Rig, from: number, to: number): Point =>
  sub(rig.bones[to]!.at, rig.bones[from]!.at);

/** How a hand holds a controller, and how far its fingers close round what is
 *  worn in it, which goes to its palm. */
function holds(
  arm: Arm,
  hand: 0 | 1,
  small: number,
  bones: Bone[],
  [body, ...worn]: Worn[],
  controllers: Model,
): Closed | null {
  if (!body) return null;
  const at = bones[arm.hand]!.at;
  const has = new Set([arm.hand, ...arm.fingers.flat().map(([bone]) => bone)]);
  const own = surface(body.model, (b) => has.has(body.bones[b]!));
  const skin = new Map([...own].map(([b, points]) => [body.bones[b]!, points]));
  const palm = skin.get(arm.hand) ?? new Float32Array();
  const fingers = arm.fingers.map((finger) => joints(finger, bones, skin));
  const handle = whole(surface(controllers, (b) => b === hand));
  const placed = () => {
    const [from, turned] = wrist(arm, hand, 1, small);
    return moved(handle, back(turned), small, add(at, turn(back(turned), from), -small));
  };
  arm.reach[1] = lift(arm, bones, palm, placed()) ?? 0;
  arm.closed = closed(fingers, placed());

  const held = worn.findLast((w) => w.held[hand]);
  if (!held) return null;
  let thing = whole(surface(held.model, () => true));
  const by = held.held[1 - hand] ? null : lift(arm, bones, palm, thing);
  if (by !== null && Math.abs(by) < MOVES) {
    held.moved = turn(arm.palm, [by, 0, 0]);
    thing = moved(thing, NONE, 1, held.moved);
  }
  return closed(fingers, thing);
}
function armOf(
  l: Limbs,
  rig: Bone[],
  maybe: (name?: string | null) => number | null,
): Arm | null {
  const [upper, lower, hand] = [maybe(l.upper_arm), maybe(l.lower_arm), maybe(l.hand)];
  if (upper === null || lower === null || hand === null) return null;
  const at = (b: number) => rig[b]!.at;
  const fingers = FINGERS.map((name) => l.fingers[name].map((b) => maybe(b)!));
  const long = fingers.slice(1).flatMap(([root]) => (root === undefined ? [] : [at(root)]));
  const middle = long.reduce((a, b) => add(a, b, 1 / long.length), [0, 0, 0] as Point);
  // One without fingers holds things with the end of its arm.
  const far = long.length ? length(sub(middle, at(hand))) : 0;
  const along = unit(long.length ? sub(middle, at(hand)) : sub(at(hand), at(lower)));
  // The palm faces down, unless a thumb or the row of fingers says more. Arms
  // at rest are to the sides, so x says which hand it is.
  const side = along[0] >= 0 ? 1 : -1;
  const across: Point = long.length > 1 ? sub(long[0]!, long.at(-1)!) : [0, 0, 1];
  const palm = unit(scale(cross(along, across), side));
  const curled = (bones: number[], i: number) =>
    bones.map((bone, k): [number, Point] => {
      const next = bones[k + 1];
      let way = along;
      if (next !== undefined) way = unit(sub(at(next), at(bone)));
      else if (k > 0) way = unit(sub(at(bone), at(bones[k - 1]!)));
      // A thumb goes across the palm.
      const toward = i === 0 ? unit(add(palm, across, -6)) : palm;
      return [bone, unit(cross(way, toward))];
    });
  return {
    reach: [far, 0],
    closed: SHUT,
    shoulder: maybe(l.shoulder),
    upper,
    lower,
    hand,
    fingers: fingers.map(curled),
    palm: frame(along, palm),
  };
}
function chainOf(
  s: Spring,
  rig: Bone[],
  get: (name: string) => number,
  capsules: Round[],
  arms: [Arm | null, Arm | null],
): Chain {
  const bones = s.bones.map(get);
  const last = bones.length - 1;
  const hung = rig[bones[0] ?? -1]?.above;
  if (hung == null) throw new Error(`spring ${s.name} hangs from nothing`);
  const follows = Object.entries(s.follows).map(([n, by]): [number, number] => [get(n), by]);
  // Hands lie on a skirt, and do not push it aside.
  const passes = (b: number) =>
    follows.length > 0 && arms.some((a) => a && [a.upper, a.lower, a.hand].includes(b));
  const [root, tip] = typeof s.radius === "number" ? [s.radius, s.radius] : s.radius;
  const links = bones.map((bone, i): Link => {
    const at = rig[bone]!.at;
    const reach =
      i < last
        ? sub(rig[bones[i + 1]!]!.at, at)
        : scale(unit(sub(at, rig[i > 0 ? bones[i - 1]! : hung]!.at)), s.end);
    const thick = root + (tip - root) * ((i + 1) / bones.length);
    const end = add(at, reach, 1);
    const clear = capsules.map((c) => {
      if (passes(c.bone)) return 0;
      const apart = length(sub(end, nearest(end, c.from, c.to)));
      return c.firm ? c.radius + thick : Math.min(c.radius + thick, apart * 0.98);
    });
    return { bone, reach, clear, thick };
  });
  const { stiffness, drag, gravity } = s;
  const [x, , z] = sub(rig[bones[0]!]!.at, rig[hung]!.at);
  const out = follows.length ? unit([x, 0, z]) : null;
  return { links, stiffness, drag, gravity, limit: toRadians(s.limit), follows, out };
}
function shiftOf(c: Change, bodies: Worn[], get: (name: string) => number): Shift {
  const morphs = Object.entries(c.morphs).flatMap(([name, by]) =>
    bodies.flatMap((body, m) => {
      const i = body.model.morphs.indexOf(name);
      return i < 0 ? [] : [[m, i, by] as [number, number, number]];
    }),
  );
  const turns = Object.entries(c.turns).map(([name, by]): [number, Turn] => {
    const [x, y, z] = by.map(toRadians) as Point;
    return [get(name), then(about([0, 0, 1], z), then(about(UP, y), about(ACROSS, x)))];
  });
  return { morphs, turns };
}
