import { expect, test } from "bun:test";
import { identityMatrix, clipMatrix } from "./math.ts";
import { Pace, inView } from "./hall.ts";

test("only what is in view is drawn", () => {
  const box = (x: number, y: number, z: number) => ({
    first: 0,
    count: 3,
    far: false,
    off: 0,
    min: [x - 0.5, y - 0.5, z - 0.5] as [number, number, number],
    max: [x + 0.5, y + 0.5, z + 0.5] as [number, number, number],
  });
  for (const reversed of [false, true]) {
    const clip = new Float32Array(16);
    clipMatrix(identityMatrix(), [-1, 1, 0.5, -0.5], identityMatrix(), reversed, clip, new Float32Array(12));
    expect(inView(clip, box(0, 0, -5))).toBe(true);
    // Behind, and off each side of the view.
    expect(inView(clip, box(0, 0, 5))).toBe(false);
    expect(inView(clip, box(7, 0, -5))).toBe(false);
    expect(inView(clip, box(-7, 0, -5))).toBe(false);
    expect(inView(clip, box(0, 4, -5))).toBe(false);
    expect(inView(clip, box(0, -4, -5))).toBe(false);
    // Some of it shows, or the viewer is in it.
    expect(inView(clip, box(5.3, 0, -5))).toBe(true);
    expect(inView(clip, box(0, 0, 0))).toBe(true);
  }
});

test("a device that does not keep up gets the light rooms, if that helps", () => {
  const run = (full: number, light: number) => {
    const pace = new Pace();
    let now = 0;
    for (let i = 0; i < 1000; i++) {
      pace.tick((now += pace.light ? light : full));
      // Some headsets draw one eye after the other.
      pace.tick(now + 0.3);
    }
    return pace.light;
  };
  expect(run(14, 7)).toBe(false);
  expect(run(28, 14)).toBe(true);
  // It is slow for another reason.
  expect(run(33, 33)).toBe(false);
});
