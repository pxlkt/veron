//! src/ui/shell/splash.rs: what everyone does to the water of a pool, from where they
//! are seen.
import { waistOf } from "../../avatar/figure.ts";
import { type Matrix, type Point, Pose } from "../geom.ts";
import type { Desktop } from "../mod.ts";
import { plan } from "../environment.ts";
import { type Dip, Splash } from "../splash.ts";
import { STANDS, floorAt, hangs } from "../walk.ts";
import * as lobby from "./lobby.ts";
import { LOUDEST } from "./theater.ts";

/** How wide someone as tall as people are is under water, the tube round them and a
 *  hand, and how high those are. */
const BODY = 0.22;
const TUBE = [0.42, 0.2] as const;
const HAND = [0.09, 0.16] as const;
/** The water that others stir lifts whoever floats by this much of it. */
const LIFTS = 0.7;
/** What is left of what people are heard to do while a film plays. */
const FILM = 0.12;

/** Someone in the room, in its own frame. */
export interface Swimmer {
  id: number;
  eyes: Point;
  small: number;
  /** How far down the ring is that they have on. */
  ring: number | null;
  hands: (Point | null)[];
}
/** What of them may be in the water. */
export function dips(floor: number, { id, eyes, small, ring, hands }: Swimmer): Dip[] {
  const [x, y, z] = eyes;
  const over = y - floor - STANDS * small;
  const feet = over > 0 ? hangs(over)[1] : 0;
  const high = Math.max(y - floor - feet, 0.1);
  const out: Dip[] = [{ id: 4 * id, at: [x, floor + feet, z], wide: BODY * Math.sqrt(small), high }];
  if (ring !== null) {
    const [wide, high] = [TUBE[0] * small, TUBE[1] * small];
    out.push({ id: 4 * id + 1, at: [x, y - ring - high / 2, z], wide, high });
  }
  for (const [i, hand] of hands.entries()) {
    if (!hand) continue;
    const [wide, high] = HAND;
    out.push({ id: 4 * id + 2 + i, at: [hand[0], hand[1] - high / 2, hand[2]], wide, high });
  }
  return out;
}
export function update(d: Desktop, since: number): void {
  const s = d.shell;
  const room = lobby.place(d);
  const ground = room && plan(room[0]).ground;
  if (!room || !ground?.pool) {
    s.splash = null;
    return;
  }
  const all = swimmers(d, room[1]);
  const splash = (s.splash ??= new Splash(ground.pool));
  const parts = all.flatMap((who) => dips(floorAt(ground, [who.eyes[0], who.eyes[2]]), who));
  splash.update(ground, s.theater.tide(d.now), parts, since);
  const { walk } = s.theater.seat[0];
  if (!walk) return;
  const up = splash.at([walk.at[0], walk.at[2]]) * LIFTS;
  walk.stir += (up - walk.stir) * (1 - Math.exp(-since * 10));
}
/** What someone does that is heard: a step is on this floor of steps.ogg. */
export type Noise = "Splash" | { Step: number };
/** How hard they do it, from 0 to 1, how loud that is, and from -1 to 1 where between
 *  left and right. */
export interface Struck {
  noise: Noise;
  hard: number;
  loud: number;
  side: number;
}
/** What there is to hear of all that since the last time. */
export function sound(d: Desktop): Struck[] {
  const { splash, struck } = d.shell;
  const hits = splash?.hits.splice(0) ?? [];
  return [...struck.splice(0), ...hits.flatMap(({ at, hard }) => hear(d, at, "Splash", hard))];
}
/** Something as it is heard from there, in the room's frame. A film all but hides it. */
export function hear(d: Desktop, [x, y, z]: Point, noise: Noise, hard: number): Struck[] {
  const { head, theater: t } = d.shell;
  const room = lobby.place(d);
  if (!room || !head) return [];
  const there: Matrix = [[1, 0, 0, x], [0, 1, 0, y], [0, 0, 1, z]];
  const [right, up, back] = Pose(Pose(Pose(room[1]).then(there)).within(head)).origin();
  const far = Math.hypot(right, up, back);
  const volume = (t.volume / LOUDEST) * (t.plays ? FILM : 1);
  // Never from one side alone: every room gives some of it back.
  return [{ noise, hard, loud: (1.2 * volume) / (1 + far / 4), side: (0.7 * right) / Math.max(far, 0.5) }];
}
/** Everyone who stands, us first. */
export function swimmers(d: Desktop, frame: Matrix): Swimmer[] {
  const { head, hands, theater: t } = d.shell;
  const within = (m: Matrix) => Pose(Pose(m).within(frame)).origin();
  const { small } = t.build;
  const ring = t.ring(t.item()) ? waistOf(t.build) * small : null;
  const own: Swimmer[] =
    head && t.stood()
      ? [{ id: 0, eyes: within(head), small, ring, hands: hands.map((h) => h && within(h)) }]
      : [];
  return [...own, ...lobby.swimmers(d, frame)];
}
