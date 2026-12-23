import { expect, test } from "bun:test";
import { along, round, take } from "./ambience.ts";

/** Seconds until it gets there, a frame at a time. */
function until(up: number, loud: number): number {
  let frames = 0;
  for (; up ** 2 !== loud && frames < 1000; frames++) up = along(up, loud, 1 / 60);
  return frames / 60;
}
test("a film has the room go quiet sooner than it comes back", () => {
  expect(until(1, 0)).toBeCloseTo(1.5, 1);
  expect(until(0, 1)).toBeCloseTo(4, 1);
  // It is hardly there at first.
  expect(along(0, 1, 0.4) ** 2).toBeCloseTo(0.01);
  expect(along(0.5, 0.25, 1)).toBe(0.5);
});
test("it goes round where it is the same again", () => {
  const rate = 1000;
  const samples = Float32Array.from({ length: 3.02 * rate }, (_, i) => i);
  const sound = { duration: 3.02, sampleRate: rate, numberOfChannels: 1, getChannelData: () => samples };
  expect(round(sound as unknown as AudioBuffer)).toBe(2);
  // From the end it goes on as if nothing were.
  expect(samples[0]).toBe(2 * rate);
  expect(samples[50]).toBe(50);
});
test("the harder a splash, the larger it sounds, and never twice the same", () => {
  expect([0.1, 0.5, 1].map((hard) => take("Splash", hard, 0)[0])).toEqual([0, 12, 18]);
  expect(take({ Step: 4 }, 1, 7)).toEqual([22, 1]);
  for (let n = 0; n < 9; n++)
    for (const noise of ["Splash", { Step: 2 }] as const)
      for (const hard of [0.1, 0.5, 1]) expect(take(noise, hard, n)).not.toEqual(take(noise, hard, n + 1));
});
