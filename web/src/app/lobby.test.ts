//! What a guest makes of what a lobby's host sends.
import { expect, test } from "bun:test";
import shape from "../../../assets/tworpian.json";
import { type Matrix, type Point, Pose, aimed } from "../ui/geom.ts";
import { pose } from "./avatar.ts";
import { Due } from "./stream.ts";
import type { Body } from "../ui/shell/tags.ts";
import { Gate } from "./voice.ts";
import { body, codeIn, read } from "./wire.ts";

const near = (a: Point, b: Point) => a.forEach((v, i) => expect(v).toBeCloseTo(b[i]!, 4));
test("a body comes back as it was sent", () => {
  const head = aimed([0.1, 1.2, -0.3], 0.7, -0.2);
  const right = aimed([0.3, 0.9, -0.5], -1.1, 0.4);
  const sent = body({ head, hands: [null, right] });
  // The host puts whose it is before it.
  const relayed = new Uint8Array([4, 7, 1, ...sent.subarray(1), 9, 0, 0]);
  const media = read(relayed.buffer);
  if (!media || !("bodies" in media)) throw new Error("no bodies");
  const them = media.bodies.get(263)!;
  for (const [a, b] of [[them.head, head], [them.hands[1], right]] as [Matrix, Matrix][])
    for (const axis of [0, 1, 2, 3]) near(Pose(a).axis(axis), Pose(b).axis(axis));
  expect(them.hands[0]).toBeNull();
  expect(media.bodies.get(9)).toEqual({ head: null, hands: [null, null] } as Body);
});
test("a code is found in whatever was pasted", () => {
  const code = "seasonal-deck-organisms-sf";
  for (const text of [code, ` ${code.toUpperCase()}\n`, `https://${code}.trycloudflare.com/?a#b`])
    expect(codeIn(text)).toBe(code);
  for (const text of ["", "two words", "https://example.com/"]) expect(codeIn(text)).toBeNull();
});
test("arms reach for the hands", () => {
  const at: Point = [-0.2, -0.45, -0.15];
  const parts = pose({ head: aimed([0, 0, 0], 0.4, 0.5), hands: [aimed(at, 0, 0), null] })!;
  expect(parts.length).toBe(6);
  near(Pose(parts[3]!).apply([0, -shape.half_arm, 0]), at);
  near(Pose(parts[2]!).apply([0, -shape.half_arm, 0]), Pose(parts[3]!).origin());
  expect(pose({ head: null, hands: [null, null] })).toBeNull();
});
test("pictures are due a moment after they could be shown", () => {
  const due = new Due();
  // Two old ones are kept for whoever joins, and then they come live, 40 ms
  // on their way, some later.
  due.came(5000, 100);
  due.came(5001, 1100);
  for (let i = 0; i < 100; i++) due.came(5010 + i * 16 + (i % 7) * 5, 4970 + i * 16);
  expect(due.at(4970)).toBeCloseTo(5260, 0);
  // A slower connection makes everything later, and a faster one sooner.
  due.came(8000, 7000);
  expect(due.at(7000)).toBe(8250);
  for (let i = 0; i < 400; i++) due.came(9000 + i * 33, 8960 + i * 33);
  expect(due.at(20000)).toBeCloseTo(20290, 0);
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
