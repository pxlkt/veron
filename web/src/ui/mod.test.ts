//! What a hand does to theater, from its ray to what the screen becomes. The
//! drawings are compared with Rust's by `bun run parity`.
import { expect, test } from "bun:test";
import { CENTER, type Matrix, type Point, Pose } from "./geom.ts";
import { HOME, HOME_RISE, around } from "./layout.ts";
import { IDLE, Router, type Sample, prepare } from "./mod.ts";
import { Registry } from "./registry.ts";
import * as camera from "./shell/camera.ts";
import * as shell from "./shell/mod.ts";
import * as theater from "./shell/theater.ts";
import type { Request } from "./shell/services.ts";

function rig() {
  const r = new Registry((r) => {
    for (const w of r.windows.values()) {
      w.transform = r.desktop.layout.room(around(0, HOME_RISE, HOME));
      [w.scale, w.opacity, w.curve, w.order] = [1, 1, 0, "Window"];
    }
  });
  const s = r.desktop.shell;
  s.guest = true;
  const head: Matrix = [[1, 0, 0, CENTER[0]], [0, 1, 0, CENTER[1]], [0, 0, 1, CENTER[2]]];
  s.head = head;
  const sent: Request[] = [];
  s.services = (request) => sent.push(request);
  const router = new Router();
  let now = 0;
  const step = (sample: Partial<Sample> = {}, seconds = 0.02) => {
    router.deliver(r, { ...IDLE, ...sample });
    shell.update(r, (now += seconds) * 1000);
    prepare(r);
  };
  /** The ray from the head to the middle of a button. */
  const toward = (b: shell.Btn): Matrix => {
    for (const { pose, size, regions } of r.desktop.frame) {
      const rect = regions.find((v) => shell.same(v.action, b))?.rect;
      if (!rect) continue;
      const [x, y, w, h] = rect;
      const at: Point = [(x + w / 2 - 0.5) * size[0], (0.5 - y - h / 2) * size[1], 0];
      const to = Pose(pose).apply(at).map((v, i) => 2 * CENTER[i]! - v) as Point;
      return Pose(head).facing(to, [0, 1, 0]);
    }
    throw new Error(`${JSON.stringify(b)} is not there`);
  };
  const press = (b: shell.Btn) => {
    const poses: Sample["poses"] = [null, toward(b)];
    step({ poses });
    expect(r.desktop.highlights.hover).toEqual(b);
    step({ poses, clicks: [false, true] });
    step({ poses });
  };
  return { r, s, sent, step, toward, press };
}
test("a hand takes a film to theater, moves seat and leaves", () => {
  const { r, s, sent, step, press } = rig();
  const id = r.open("film", "A film", [1280, 720]);
  r.emit({ Requested: [id, "Fullscreen", true] });
  step();
  step({}, 1);
  press({ Answer: [id, true] });
  step({}, 3);
  expect(s.theater.amount(r.desktop.now)).toBe(1);
  expect(s.theater.watching()).toBe(true);
  expect(r.desktop.frame).toEqual([]);
  step({ taskbar: true });
  step({}, 1);
  expect(r.desktop.frame.map((v) => v.key)).toEqual(["now.screen", "theater"]);
  press({ Side: "Seats" });
  press({ Seat: 3 });
  expect(s.theater.world(r.desktop.now, r.desktop.layout.stands())!.blink).toBeGreaterThan(0);
  step({}, 1);
  expect(s.theater.seat[0].seat).toBe(3);
  press("Exit");
  step({}, 2);
  expect(s.theater.screen).toBeNull();
  expect(sent.map((v) => ("screen" in v ? "screen" : v))).toEqual(["screen", "screen"]);
});
test("a trigger held down presses once", () => {
  const { r, s, step, toward } = rig();
  const id = r.open("film", "Film", [1280, 720]);
  step();
  theater.answer(r, id, true);
  step({}, 3);
  step({ taskbar: true });
  step({}, 1);
  const poses: Sample["poses"] = [null, toward("Lights")];
  for (let i = 0; i < 5; i++) step({ poses, clicks: [false, true] });
  expect(s.theater.lights).toBe(true);
});
/** In theater, with the camera open. */
function filming() {
  const all = rig();
  const { r, s, step } = all;
  s.sees = true;
  const id = r.open("film", "Film", [1280, 720]);
  step();
  theater.answer(r, id, true);
  step({}, 3);
  shell.click(r, { Camera: "Toggle" });
  step({}, 1);
  const act = (act: camera.Act) => shell.click(r, { Camera: act });
  const go = (sample: Partial<Sample>, frames: number) => {
    for (let i = 0; i < frames; i++) step(sample, 0.016);
  };
  const view = () => camera.finder(r.desktop)!.view;
  /** How far ahead of the camera our eyes are. */
  const seen = () => -Pose(Pose(view().pose).inverse()).apply(CENTER)[2];
  /** A laser from before the window at its middle. */
  const aim = () => Pose(Pose(camera.stood(r.desktop)).then([[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0.4]])).then([[1, 0, 0, 0], [0, 1, 0, 0.02], [0, 0, 1, 0]]);
  expect(s.camera.open()).toBe(true);
  return { ...all, act, go, view, seen, aim };
}
const apart = (a: Matrix, b: Matrix) => {
  const [p, q] = [Pose(a).origin(), Pose(b).origin()];
  return Math.hypot(...p.map((v, i) => v - q[i]!));
};
test("the camera looks away from us or at us, and takes one when it is told", () => {
  const { s, act, go, seen } = filming();
  const taken = () => {
    const was = s.camera.request;
    s.camera.request = false;
    return was;
  };
  expect(seen()).toBeLessThan(-0.5);
  act("Flip");
  expect(seen()).toBeGreaterThan(0.5);
  act("Take");
  expect(taken()).toBe(true);
  act("Timer");
  go({}, 280);
  expect(taken()).toBe(false);
  go({}, 60);
  expect(taken()).toBe(true);
  // Pressed again it is called off.
  act("Timer");
  go({}, 100);
  act("Timer");
  go({}, 400);
  expect(taken()).toBe(false);
});
test("a drone has the sticks and nobody walks", () => {
  const { r, s, act, go, view } = filming();
  act("Drone");
  go({}, 2);
  const [window, start] = [camera.stood(r.desktop), view().pose];
  go({ sticks: [[0, 1], [0, 0]] }, 60);
  expect(s.theater.stood()).toBe(false);
  expect(apart(camera.stood(r.desktop), window)).toBeLessThan(1e-3);
  expect(apart(view().pose, start)).toBeGreaterThan(1);
  go({}, 60);
  // The right stick has it rise: up is up here.
  const low = Pose(view().pose).origin()[1];
  go({ sticks: [[0, 0], [0, 1]] }, 30);
  expect(Pose(view().pose).origin()[1]).toBeGreaterThan(low + 0.2);
});
test("a grip holds the camera, and it stays where it is let go", () => {
  const { r, go, aim } = filming();
  const was = camera.stood(r.desktop);
  const ray = aim();
  go({ poses: [null, ray] }, 2);
  go({ poses: [null, ray], grips: [false, true] }, 2);
  const to = ray.map((row, i) => row.map((v, k) => (i === 0 && k === 3 ? v + 0.4 : v))) as Matrix;
  go({ poses: [null, to], grips: [false, true] }, 60);
  go({ poses: [null, to] }, 30);
  expect(apart(camera.stood(r.desktop), was)).toBeCloseTo(0.4, 1);
  go({}, 60);
  expect(apart(camera.stood(r.desktop), was)).toBeCloseTo(0.4, 1);
});
