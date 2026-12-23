import { expect, test } from "bun:test";
import { type World, plan } from "../environment.ts";
import { STANDS, floorAt } from "../walk.ts";
import { Steps } from "./steps.ts";

/** What someone is heard on who walks along z for three seconds. */
function walk(world: World, x: number, from: number, speed = 0.8, up = 0): number[] {
  const { ground } = plan(world);
  const steps = new Steps();
  return Array.from({ length: 180 }, (_, i) => {
    const z = from + (speed * i) / 60;
    const y = floorAt(ground, [x, z]) + STANDS + up;
    return steps.update(ground, 0, [{ id: 0, eyes: [x, y, z], small: 1 }], 1 / 60).map((s) => s.on);
  }).flat();
}
test("whoever walks is heard on what they walk on", () => {
  expect(walk("Cinema", 0, 1)[0]).toBe(2);
  expect(walk("Penthouse", 0, 0)[0]).toBe(1);
  expect(walk("Penthouse", 0, 5)[0]).toBe(0);
  expect(walk("Lake", 0, 25)[0]).toBe(1);
  expect(walk("WavePool", 0, 9.5)[0]).toBe(3);
  expect(walk("WavePool", 0, -1)[0]).toBe(4);
});
test("who only leans or floats makes no steps", () => {
  expect(walk("Cinema", 0, 1, 0.2)).toEqual([]);
  expect(walk("WavePool", 0, -9, 0.8, 0.5)).toEqual([]);
});
