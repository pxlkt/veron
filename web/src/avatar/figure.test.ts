//! A walk goes as it does on the desktop: the_browser_walks_the_same_way in
//! src/avatar/tests.rs writes walk.json.
import { expect, test } from "bun:test";
import { type Point, aimed } from "../ui/geom.ts";
import { Figure, RELAXED, type Stance } from "./figure.ts";
import { SHUT } from "./hold.ts";
import type { Rig } from "./rig.ts";
import { NONE, length, sub } from "./turn.ts";
import walk from "./walk.json";

const arm = (upper: number) => ({
  shoulder: null,
  upper,
  lower: upper + 1,
  hand: upper + 2,
  fingers: [[], [], [], [], []],
  palm: NONE,
  reach: [0, 0],
  closed: SHUT,
});
const leg = (upper: number) => ({ upper, lower: upper + 1, foot: upper + 2 });
const nothing = { morphs: [], turns: [] };
const rig = {
  bones: walk.bones.map(([above, at]) => ({ name: "", above, at })),
  models: [],
  eyes: [0, 1.5, 0.08],
  top: 0.12,
  head: 2,
  crown: [],
  near: [],
  trunk: [0, 1],
  hips: 0,
  chest: 1,
  sight: [],
  arms: [arm(9), arm(12)],
  legs: [leg(3), leg(6)],
  tail: [],
  chains: [],
  capsules: [],
  face: { mouth: [nothing, nothing, nothing], blink: [nothing, nothing], expressions: new Map() },
  seat: 0.09,
  back: 0.09,
  thigh: 0.1,
  grips: [null, null],
} as unknown as Rig;

test("a walk goes as it does on the desktop", () => {
  const figure = new Figure(rig, 1);
  for (const [n, [head, sits]] of (walk.heads as [Point, boolean][]).entries()) {
    const [x, z, yaw] = head;
    const stance: Stance = sits ? { Seated: walk.seat } : { Standing: { floor: walk.floor, air: 0 } };
    const now = { head: aimed([x, 0, z], yaw, 0), stance, mouth: [0, 0, 0] as Point, expression: null };
    figure.step({ ...now, hands: [null, null], curls: [RELAXED, RELAXED], holds: false, ring: false }, 1 / 72);
    if (n % walk.every !== walk.every - 1) continue;
    const there = walk.frames[(n + 1) / walk.every - 1] as Point[];
    for (const [bone, at] of figure.posed.at.entries())
      expect(length(sub(at, there[bone]!)), `bone ${bone} in frame ${n}`).toBeLessThan(4e-3);
  }
});
