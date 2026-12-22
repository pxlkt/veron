import { expect, test } from "bun:test";
import { PAGE_VIEW } from "../contract.ts";
import { CENTER, type Matrix, type Pair, Pose } from "../ui/geom.ts";
import { Headset, Page, bent } from "./hands.ts";

/** A page this large, and what it is told of. */
function page([w, h]: Pair) {
  const [canvas, all] = [new EventTarget(), new EventTarget()];
  Object.assign(canvas, { clientWidth: w, clientHeight: h });
  Object.assign(globalThis, {
    window: all,
    addEventListener: all.addEventListener.bind(all),
    matchMedia: () => ({ matches: true }),
    document: { pointerLockElement: null, exitPointerLock: () => lock(null) },
  });
  const lock = (what: unknown) => Object.assign(document, { pointerLockElement: what });
  Object.assign(canvas, { requestPointerLock: () => lock(canvas) });
  const at = new Page(canvas as HTMLCanvasElement);
  const send = (to: EventTarget, type: string, what: object) =>
    to.dispatchEvent(Object.assign(new Event(type), what));
  return {
    at,
    point: (clientX: number, clientY: number) => send(canvas, "pointermove", { clientX, clientY }),
    key: (type: string, code: string) => send(all, type, { code }),
    move: (movementX: number, movementY: number) => send(canvas, "pointermove", { movementX, movementY }),
    drag: (from: Pair, to: Pair) => {
      const at = ([clientX, clientY]: Pair) => ({ clientX, clientY, button: 0 });
      send(canvas, "pointerdown", at(from));
      send(canvas, "pointermove", at(to));
      send(all, "pointerup", at(to));
    },
  };
}
const ahead = (m: Matrix) => Pose(m).axis(2).map((v) => -v);
test("a ray goes through its place on the page", () => {
  const { at, point } = page([1600, 800]);
  point(800, 400);
  expect(ahead(at.read(0, false).sample.poses[1]!)[2]).toBeCloseTo(-1);
  point(1600, 0);
  const { head, sample } = at.read(0, false);
  const [x, y, z] = ahead(sample.poses[1]!) as [number, number, number];
  expect(x / -z).toBeCloseTo(PAGE_VIEW * 2);
  expect(y / -z).toBeCloseTo(PAGE_VIEW);
  expect(Pose(head!).origin()).toEqual(CENTER);
});
test("keys turn the head while they are held", () => {
  const { at, key } = page([1600, 800]);
  key("keydown", "ArrowRight");
  at.read(0.1, false);
  key("keyup", "ArrowRight");
  const [x] = ahead(at.read(0.1, false).head!);
  expect(x).toBeGreaterThan(0.1);
  expect(ahead(at.read(1, false).head!)[0]).toBe(x!);
});
test("keys are the left stick, as far any way", () => {
  const { at, key } = page([1600, 800]);
  key("keydown", "KeyW");
  expect(at.read(1, false).sample.sticks).toEqual([[0, 1], [0, 0]]);
  key("keydown", "KeyD");
  const [[x, y]] = at.read(1, false).sample.sticks;
  expect([x, y]).toEqual([Math.SQRT1_2, Math.SQRT1_2].map((v) => expect.closeTo(v)));
  key("keydown", "KeyA");
  key("keyup", "KeyW");
  expect(at.read(1, false).sample.sticks[0]).toEqual([0, 0]);
});
test("a locked mouse turns the head by itself", () => {
  const { at, point, move } = page([1600, 800]);
  point(1600, 0);
  at.lock();
  move(100, 0);
  const { head, sample } = at.read(0, false);
  // To the right, as the mouse goes, and what they point at is ahead.
  expect(ahead(head!)[0]).toBeGreaterThan(0.1);
  expect(sample.poses[1]).toEqual(head);
  at.free();
  move(100, 0);
  expect(at.read(0, false).head).toEqual(head);
});
test("a drag turns the head, and a press does not", () => {
  const { at, drag } = page([1600, 800]);
  drag([800, 400], [802, 400]);
  expect(at.dragged).toBe(false);
  expect(ahead(at.read(0, false).head!)[0]).toBeCloseTo(0);
  // The picture goes along to the right, so they look left.
  drag([800, 400], [1000, 400]);
  expect(at.dragged).toBe(true);
  expect(ahead(at.read(0, false).head!)[0]).toBeLessThan(-0.1);
});
test("a gamepad walks, looks and presses", () => {
  const { at, key } = page([1600, 800]);
  const pad = (axes: number[], ...held: number[]) => {
    const buttons = Array.from({ length: 17 }, (_, i) => ({ pressed: held.includes(i) }));
    const all = [null, { connected: true, mapping: "standard", axes, buttons }];
    Object.defineProperty(navigator, "getGamepads", { value: () => all, configurable: true });
  };
  // Sticks that rest are never quite in the middle.
  pad([0.05, -0.08, 0.1, 0]);
  const rests = at.read(1, false);
  expect(rests.sample.sticks[0].map(Math.abs)).toEqual([0, 0]);
  expect(ahead(rests.head!)[0]).toBeCloseTo(0);
  // Ahead and to the right, and never faster than all the way.
  pad([0, -1, 1, 0], 0, 10);
  const { head, sample } = at.read(0.1, false);
  expect(sample.sticks[0][1]).toBeCloseTo(1);
  expect(ahead(head!)[0]).toBeGreaterThan(0.1);
  expect([sample.jump, sample.run, sample.face, sample.taskbar]).toEqual([true, true, false, false]);
  key("keydown", "KeyW");
  expect(at.read(0, false).sample.sticks[0][1]).toBeCloseTo(1);
  // B closes the menu, and does not open it.
  pad([0, 0, 0, 0], 1);
  expect(at.read(0, false).sample.taskbar).toBe(false);
  expect(at.read(0, true).sample.taskbar).toBe(true);
  Reflect.deleteProperty(navigator, "getGamepads");
});
test("controllers come as hands", async () => {
  const pose = (x: number) => ({
    transform: { matrix: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, 1, 2, 1] },
  });
  const button = (pressed: boolean) => ({ pressed });
  const off = button(false);
  const left = {
    handedness: "left",
    targetRaySpace: pose(-1),
    gamepad: { axes: [0, 0, 0, 0.2], buttons: [off, off, off, off, button(true), off] },
  };
  const right = {
    handedness: "right",
    targetRaySpace: pose(1),
    gamepad: { axes: [0, 0, 0.9, 0], buttons: [] },
  };
  const session = Object.assign(new EventTarget(), {
    inputSources: [left, right],
    requestReferenceSpace: async () => ({}),
  });
  const headset = await Headset.of(session as unknown as XRSession);
  session.dispatchEvent(Object.assign(new Event("selectstart"), { inputSource: right }));
  const { head, sample } = headset.read({
    getViewerPose: () => pose(0),
    getPose: (space: object) => space,
  } as unknown as XRFrame);
  expect(head!.map((row) => row[3])).toEqual([0, 1, 2]);
  expect(sample.poses.map((p) => p![0][3])).toEqual([-1, 1]);
  expect(sample.clicks).toEqual([false, true]);
  expect([sample.taskbar, sample.face]).toEqual([true, false]);
  expect([sample.scroll[0], sample.stick]).toEqual([0.9, 1]);
});
test("what else wants the arrows has them, and nobody looks round", () => {
  const { at, key } = page([1600, 800]);
  key("keydown", "ArrowRight");
  key("keydown", "ArrowUp");
  const { head, sample } = at.read(0.1, false, true);
  expect(ahead(head!)[0]).toBeCloseTo(0);
  expect(sample.sticks[1]).toEqual([1, 1]);
});
test("a finger is curled as far as its joints are bent", () => {
  const finger = (turn: number) => {
    const at: [number, number, number][] = [[0, 0, 0]];
    for (let i = 0, a = 0; i < 4; i++, a += turn)
      at.push([0, at[i]![1] - Math.sin(a) * 0.03, at[i]![2] - Math.cos(a) * 0.03]);
    return bent(at, 3.6);
  };
  expect(finger(0)).toBe(0);
  expect(finger(0.6)).toBeCloseTo(0.5);
  expect(finger(1.3)).toBe(1);
});
test("a bare fist holds on until it opens", async () => {
  const session = Object.assign(new EventTarget(), {
    requestReferenceSpace: async () => ({}),
    inputSources: [] as unknown[],
  });
  const at = await Headset.of(session as unknown as XRSession);
  let turn = 0;
  /** Where each joint is, by its name, of a hand with its fingers turned so. */
  const place = (name: string) => {
    const parts = ["metacarpal", "phalanx-proximal", "phalanx-intermediate", "phalanx-distal", "tip"];
    const nth = parts.findIndex((p) => name.endsWith(p));
    let [y, z] = [0, 0];
    for (let i = 0; i < nth; i++) {
      y -= Math.sin(i * turn) * 0.03;
      z -= Math.cos(i * turn) * 0.03;
    }
    return { transform: { matrix: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, y, z, 1] } };
  };
  session.inputSources = [{ handedness: "right", hand: { get: (name: string) => name }, targetRaySpace: "tip" }];
  const read = (to: number) => {
    turn = to;
    return at.read({
      getViewerPose: () => null,
      getPose: (name: string) => place(name),
      getJointPose: (name: string) => place(name),
    } as unknown as XRFrame);
  };
  const open = read(0);
  expect(open).toMatchObject({ bare: true, sample: { grips: [false, false] } });
  expect(open.curls[1]).toEqual([0, 0, 0, 0, 0]);
  expect(read(1.2).sample.grips).toEqual([false, true]);
  // Not at the first finger that is a little looser.
  expect(read(0.8).sample.grips).toEqual([false, true]);
  expect(read(0.5).sample.grips).toEqual([false, false]);
  expect(read(0.8).sample.grips).toEqual([false, false]);
});
