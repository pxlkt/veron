//! What a guest makes of what a lobby's host sends.
import { expect, test } from "bun:test";
import { RELAXED } from "../avatar/figure.ts";
import { type Matrix, type Point, Pose, aimed } from "../ui/geom.ts";
import type { Body } from "../ui/shell/tags.ts";
import { Gate } from "./voice.ts";
import { body, codeIn, read, voice } from "./wire.ts";

const near = (a: Point, b: Point) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 4));
test("a body comes back as it was sent", () => {
  const head = aimed([0.1, 1.2, -0.3], 0.7, -0.2);
  const right = aimed([0.3, 0.9, -0.5], -1.1, 0.4);
  const sent = body({ head, hands: [null, right], curls: [RELAXED, [0, 0.2, 0.4, 0.6, 1]], stands: true });
  // The host puts whose it is before it.
  const relayed = new Uint8Array([4, 7, 1, ...sent.subarray(1), 9, 0, 0]);
  const media = read(relayed.buffer);
  if (!media || !("bodies" in media)) throw new Error("no bodies");
  const them = media.bodies.get(263)!;
  for (const [a, b] of [[them.head, head], [them.hands[1], right]] as [Matrix, Matrix][])
    for (const axis of [0, 1, 2, 3]) near(Pose(a).axis(axis), Pose(b).axis(axis));
  expect(them.hands[0]).toBeNull();
  expect(them.curls).toEqual([RELAXED, [0, 0.2, 0.4, 0.6, 1]]);
  expect(them.stands).toBe(true);
  const nobody: Body = { head: null, hands: [null, null], curls: [RELAXED, RELAXED], stands: false, camera: null };
  expect(media.bodies.get(9)).toEqual(nobody);
});
test("a camera comes after everything else of whose it is", () => {
  const camera = aimed([1, 0.4, -2], 2, -0.3);
  const place = new Uint8Array(new Float32Array([1, 2, 3].flatMap((k) => Pose(camera).axis(k))).buffer);
  const media = read(new Uint8Array([4, 7, 0, 16, ...place, 9, 0, 8]).buffer);
  if (!media || !("bodies" in media)) throw new Error("no bodies");
  const { head, camera: seen } = media.bodies.get(7)!;
  expect(head).toBeNull();
  for (const axis of [0, 1, 2, 3]) near(Pose(seen!).axis(axis), Pose(camera).axis(axis));
  expect(media.bodies.get(9)).toMatchObject({ stands: true, camera: null });
});
test("a code is found in whatever was pasted", () => {
  const code = "seasonal-deck-organisms-sf";
  for (const text of [code, ` ${code.toUpperCase()}\n`, `https://${code}.trycloudflare.com/?a#b`])
    expect(codeIn(text)).toBe(code);
  for (const text of ["", "two words", "https://example.com/"]) expect(codeIn(text)).toBeNull();
});
test("what someone says comes back with when they said it", () => {
  // The host puts whose it is before it.
  const sent = voice({ time: 4096 * 3 + 700, held: 5, opus: new Uint8Array([8, 9]) });
  const media = read(new Uint8Array([sent[0]!, 7, 1, ...sent.subarray(1)]).buffer);
  expect(media).toEqual({ id: 263, voice: { time: 700, held: 5, opus: new Uint8Array([8, 9]) } });
});
test("only speech goes out, and all of it", () => {
  const gate = new Gate();
  const packet = (level: number) => new Float32Array(960).fill(level);
  const pass = (level: number, count: number) =>
    Array.from({ length: count }, () => gate.pass(packet(level)).length);
  const all = (counts: number[]) => counts.reduce((a, b) => a + b, 0);
  expect(all(pass(0.002, 200))).toBe(0);
  // What came just before is let out with it.
  expect(pass(0.05, 1)).toEqual([7]);
  expect(all(pass(0.05, 49))).toBe(49);
  // It goes on through a short pause, and then stops.
  expect(all(pass(0.002, 60))).toBe(24);
  // A louder room is no speech for long.
  pass(0.02, 3000);
  expect(all(pass(0.02, 50))).toBe(0);
});
