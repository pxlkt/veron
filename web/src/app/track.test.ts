//! When what comes from a lobby's host is due, and how its sound gets there.
//! src/lobby/due.rs and track.rs have the same tests.
import { expect, test } from "bun:test";
import { Due } from "./due.ts";
import { RATE, Track } from "./track.ts";

const MS = 1000;
test("it waits for nearly all, and no longer", () => {
  const due = new Due();
  const after = () => Math.floor(due.at(0) / MS);
  let t = 0;
  /** Pictures 16 ms apart, each on its way for so long. */
  const run = (ms: number, took: (i: number) => number) => {
    for (let i = 0; i < Math.floor(ms / 16); i++)
      due.came(t + (i * 16 + took(i)) * MS, t + i * 16 * MS);
    t += ms * MS;
  };
  // The connection is slow at first, and then steady.
  run(1000, (i) => Math.max(200 - i * 8, 40));
  run(1000, () => 40);
  expect(after()).toBe(44);
  // Something late now and then is waited for, and is not worse for it.
  run(9000, (i) => (i % 100 === 99 ? 70 : 40));
  expect(after()).toBe(74);
  // Better again, it goes back slowly, and is not told by one alone.
  run(10_500, () => 40);
  const before = due.at(0);
  run(2000, (i) => (i === 50 ? 90 : 40));
  expect(Math.abs(before - due.at(0) - 10 * MS)).toBeLessThan(MS);
  run(6000, () => 40);
  expect(after()).toBe(44);
  // Everything stops for a while, and then comes at once.
  due.came(t + 20 * MS, t - 20 * MS);
  run(2000, (i) => Math.max(900 - i * 16, 40));
  expect(after()).toBe(94);
  run(12_000, () => 40);
  // All of it later, it follows at once, both ways.
  run(1500, () => 300);
  expect(after()).toBe(304);
  run(11_000, () => 40);
  expect(after()).toBe(44);
  expect(due.stamp(due.at(77))).toBeCloseTo(77);
});

test("a stall is forgotten", () => {
  // What waited comes within 250 to 850 ms, so that more or less of it is in
  // the second slice.
  for (let faster = 8; faster <= 12; faster += 0.5) {
    const due = new Due();
    let t = 0;
    const run = (count: number, took: (i: number) => number) => {
      for (let i = 0; i < count; i++, t += 16 * MS) due.came(t + took(i) * MS, t);
    };
    run(750, () => 40);
    run(125, (i) => Math.max(900 - i * faster, 40));
    expect(Math.floor(due.at(0) / MS)).toBe(44);
  }
});

const PACKET = RATE / 100;
const BLOCK = 128;
const packet = (i: number) => {
  const v = Float32Array.from({ length: PACKET }, (_, k) =>
    0.3 * Math.sin(((i * PACKET + k) * 440 * 2 * Math.PI) / RATE),
  );
  return [v, v];
};
/** No step of the tone is bigger than this, but for where it is blended. */
const STEP = ((0.3 * 440 * 2 * Math.PI) / RATE) * 1.6;
/** Packets of a tone, each due 20 ms after it is there but for what `late`
 *  and `slower` say, in milliseconds. Gives what is played, and how far off
 *  it is after each packet. */
function hear(count: number, late: (i: number) => number, slower: (i: number) => number) {
  const track = new Track(2);
  const out: number[] = [];
  const off: number[] = [];
  let next = 0;
  for (let block = 0; block * BLOCK < count * PACKET; block++) {
    const now = (block * BLOCK * 1e6) / RATE;
    const i = Math.floor(now / 10_000);
    while (next <= i - late(i) && next < count) track.hear(next * 10_000, packet(next++));
    const part = [new Float32Array(BLOCK), new Float32Array(BLOCK)];
    track.play(now - 20_000 - slower(i) * MS, part);
    expect(part[1]).toEqual(part[0]!);
    out.push(...part[0]!);
    off[i] = track.off;
  }
  const rest = out.slice(PACKET * 3);
  let [most, silent] = [0, 0];
  rest.forEach((v, i) => {
    if (i) most = Math.max(most, Math.abs(v - rest[i - 1]!));
    if (v === 0) silent++;
  });
  return { out, off, most, silent };
}
test("it goes where it is due, and nobody hears", () => {
  const at = (i: number) => (i < 100 ? 0 : i < 200 ? 6 : i < 300 ? 80 : 0);
  const { out, off, most, silent } = hear(400, () => 0, at);
  const begins = out.findIndex((v) => v !== 0);
  expect(Math.abs(begins - PACKET * 2)).toBeLessThan(BLOCK + 2);
  expect(most).toBeLessThan(STEP);
  expect(silent).toBeLessThan(10);
  for (const i of [99, 199, 240, 340, 399]) expect(Math.abs(off[i]!)).toBeLessThan(8 * MS);
  expect(Math.abs(off[399]!)).toBeLessThan(2 * MS);
});
test("what is late is guessed", () => {
  const { out, most, silent } = hear(200, (i) => (i >= 60 && i < 64 ? 4 : i === 120 ? 3 : 0), () => 0);
  expect(most).toBeLessThan(STEP);
  expect(silent).toBeLessThan(10);
  for (let i = 3; i < 200; i++) {
    const part = out.slice(i * PACKET, (i + 1) * PACKET);
    const loud = Math.sqrt(part.reduce((sum, v) => sum + v * v, 0) / PACKET);
    expect(loud).toBeGreaterThan(0.05);
  }
});
test("after a stall it is on time again", () => {
  // Everything stops for a second and then comes at once.
  const { out, off, most, silent } = hear(400, (i) => (i >= 100 && i < 200 ? i - 99 : 0), () => 0);
  for (const i of [201, 210, 250, 399]) expect(Math.abs(off[i]!)).toBeLessThan(8 * MS);
  expect(out.slice(PACKET * 203).every((v, i, all) => !i || Math.abs(v - all[i - 1]!) < STEP)).toBe(true);
  expect(most).toBeLessThan(0.1);
  // But for what was guessed and what was already there.
  expect(silent / PACKET).toBeLessThan(97);
});
test("silence is not sent, and takes as long", () => {
  const track = new Track(2);
  for (const i of [0, 1, 2, 3, 4, 50, 51, 52, 53, 54]) track.hear(i * 10_000, packet(i));
  const out: number[] = [];
  for (let block = 0; out.length < RATE * 0.6; block++) {
    const part = [new Float32Array(BLOCK), new Float32Array(BLOCK)];
    track.play((block * BLOCK * 1e6) / RATE, part);
    out.push(...part[0]!);
  }
  const loud = (from: number, to: number) => {
    const part = out.slice(from * 48, to * 48);
    return Math.sqrt(part.reduce((sum, v) => sum + v * v, 0) / part.length);
  };
  expect(Math.min(loud(10, 45), loud(510, 545))).toBeGreaterThan(0.15);
  expect(loud(130, 495)).toBeLessThan(1e-3);
});
