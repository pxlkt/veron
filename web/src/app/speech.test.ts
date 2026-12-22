import { expect, test } from "bun:test";
import { Speech } from "./speech.ts";

const RATE = 48000;
const PACKET = 960;
const TAU = 2 * Math.PI;
/** Something like a voice, as in src/lobby/voice/mic.rs: a buzz through a mouth
 *  that moves, in words. */
function voice(seconds: number): number[] {
  const ring = [[0, 0], [0, 0], [0, 0]];
  let phase = 0;
  return Array.from({ length: seconds * RATE }, (_, i) => {
    const t = i / RATE;
    phase += (120 + 25 * Math.sin(t * 2.3 * TAU)) / RATE;
    const click = phase >= 1 ? 1 : 0;
    phase -= click;
    const open = [0.5 + 0.5 * Math.sin(t * 1.7 * TAU), 0.5 + 0.5 * Math.cos(t * 2.9 * TAU)] as const;
    const tones = [300 + 500 * open[0], 900 + 1300 * open[1], 2500];
    const r = Math.exp((-Math.PI * 90) / RATE);
    let v = 0;
    for (const [k, hz] of tones.entries()) {
      const [a, b] = ring[k] as [number, number];
      const out = click + 2 * r * Math.cos((TAU * hz) / RATE) * a - r * r * b;
      ring[k] = [out, a];
      v += out;
    }
    return v * 0.012 * Math.abs(Math.sin((t * 3.1 * TAU) / 2)) ** 0.4;
  });
}
let seed = 7;
const hiss = () => {
  seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
  return seed / 2 ** 32 - 0.5;
};
const noise = (seconds: number, loud: number) => Array.from({ length: seconds * RATE }, () => hiss() * loud);
/** Keys that go down eight times a second, far louder than a voice. */
const typing = (seconds: number) =>
  Array.from({ length: seconds * RATE }, (_, i) => hiss() * Math.exp(-(i % (RATE / 8)) / 200));

test("it speaks only when spoken to", async () => {
  const file = new URL(import.meta.resolve("@jitsi/rnnoise-wasm/dist/rnnoise.wasm"));
  const speech = await Speech.of(await Bun.file(file).arrayBuffer());
  const hear = (samples: number[]) => {
    let packets = 0;
    for (let i = 0; i + PACKET <= samples.length; i += PACKET)
      packets += speech.pass(new Float32Array(samples.slice(i, i + PACKET))).length;
    return packets;
  };
  expect(hear(noise(2, 0.02))).toBe(0);
  expect(hear(noise(2, 0.3))).toBe(0);
  expect(hear(typing(3))).toBe(0);
  expect(hear(voice(3))).toBeGreaterThan(100);
  // It stops a moment after they do.
  expect(hear(noise(2, 0.02))).toBeLessThan(30);
  expect(hear(noise(1, 0.02))).toBe(0);
});
