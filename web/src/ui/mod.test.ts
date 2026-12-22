//! What a hand does to theater, from its ray to what the screen becomes. The
//! drawings are compared with Rust's by `bun run parity`.
import { expect, test } from "bun:test";
import { CENTER, type Matrix, type Point, Pose } from "./geom.ts";
import { HOME, HOME_RISE, around } from "./layout.ts";
import { IDLE, Router, type Sample, prepare } from "./mod.ts";
import { Registry } from "./registry.ts";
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
