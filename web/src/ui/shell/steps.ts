//! src/ui/shell/steps.rs: everyone's steps, which are heard as what they walk on, from
//! where they are seen.
import type { Pair, Point } from "../geom.ts";
import type { Desktop } from "../mod.ts";
import { plan } from "../environment.ts";
import { type Ground, STANDS, floorAt, sea, treadAt } from "../walk.ts";
import * as lobby from "./lobby.ts";
import { type Struck, hear, swimmers } from "./splash.ts";

/** Whoever goes slower than this only leans, in meters a second. */
const LEANS = 0.35;
/** Nobody goes this fast: they are somewhere else all of a sudden. */
const JUMPS = 12;
/** How long legs are, as a share of what is known of how tall they are. */
const LEGS = 0.85;
/** Whose eyes are this far above where they would stand is off the floor. */
const OFF = 0.15;
/** A floor is wet from this deep on. */
const WET = 0.04;
/** Of the kinds of floor in steps.ogg, the last is water. */
const WATER = 4;

/** Someone who walks. */
interface Walker {
  id: number;
  at: Pair;
  /** Meters a second, as of late. */
  fast: number;
  /** How much of a step they have done, and for how long they are off the floor. */
  done: number;
  off: number;
}
/** Someone's foot came down: on which floor of steps.ogg, and how hard, from 0 to 1. */
export interface Step {
  at: Point;
  on: number;
  hard: number;
}
export class Steps {
  private walkers: Walker[] = [];
  /** How many there have been, and on what the last was. */
  taken: [number, number | null] = [0, null];
  /** `who` is where the eyes of everyone who stands are, and how large they are. */
  update(ground: Ground, tide: number, who: { id: number; eyes: Point; small: number }[], since: number): Step[] {
    if (since <= 0) return [];
    const steps: Step[] = [];
    this.walkers = who.map(({ id, eyes: [x, y, z], small }) => {
      const w = this.walkers.find((w) => w.id === id) ?? { id, at: [x, z] as Pair, fast: 0, done: 0.5, off: 0 };
      const far = Math.hypot(x - w.at[0], z - w.at[1]);
      w.at = [x, z];
      const floor = floorAt(ground, [x, z]);
      const put = (hard: number) => {
        const deep = (sea(ground, [x, z], tide)?.height ?? floor) - floor;
        steps.push({ at: [x, floor, z], on: deep > WET ? WATER : treadAt(ground, [x, z]), hard });
      };
      if (far > JUMPS * since) [w.fast, w.done, w.off] = [0, 0.5, 0];
      else if (y - floor - STANDS * small > OFF) w.off += since;
      else if (w.off > 0) {
        // Down again. A stair is no jump.
        if (w.off > 0.2) put(1);
        [w.off, w.done] = [0, 0];
      } else {
        w.fast += (far / since - w.fast) * (1 - Math.exp(-since * 9));
        if (w.fast > LEANS) {
          const legs = LEGS * small;
          w.done += far / ((w.fast / Math.sqrt(9.81 * legs)) ** 0.6 * legs);
          if (w.done >= 1) {
            w.done = Math.min(w.done - 1, 0.5);
            put(Math.min(0.35 + 0.18 * w.fast, 1));
          }
          // The next one begins at once.
        } else w.done = 0.5;
      }
      return w;
    });
    if (steps.length) this.taken = [this.taken[0] + steps.length, steps.at(-1)!.on];
    return steps;
  }
}
export function update(d: Desktop, since: number): void {
  const s = d.shell;
  const room = lobby.place(d);
  if (!room) {
    s.steps = new Steps();
    return;
  }
  const { ground } = plan(room[0]);
  const steps = s.steps.update(ground, s.theater.tide(d.now), swimmers(d, room[1]), since);
  s.struck.push(...steps.flatMap(({ at, on, hard }): Struck[] => hear(d, at, { Step: on }, hard)));
}
