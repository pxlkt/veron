import { expect, test } from "bun:test";
import { plan } from "./environment.ts";
import { plunge } from "./splash.ts";

const { ground } = plan("WavePool");
test("a plunge throws drops, and rings come back from the walls", () => {
  const near = plunge(ground, [0, -8], 0, 0.12);
  expect(near.count()).toBeGreaterThan(20);
  expect(near.hits.length).toBeGreaterThan(0);
  expect(near.at([4, -8])).toBe(0);
  const later = plunge(ground, [0, -8], 0, 4.4);
  expect(later.count()).toBe(0);
  const wall = Array.from({ length: 10 }, (_, i) => Math.abs(later.at([-7 + i * 0.1, -8])));
  expect(Math.max(...wall)).toBeGreaterThan(0.001);
});
test("once the water is still it costs nothing", () => {
  const splash = plunge(ground, [0, -8], 0, 0.5);
  for (let i = 0; i < 60 * 30; i++) splash.update(ground, i / 60, [], 1 / 60);
  const { revision } = splash;
  splash.update(ground, 0, [], 1 / 60);
  expect(splash.revision).toBe(revision);
  expect(splash.at([0, -8])).toBe(0);
});
