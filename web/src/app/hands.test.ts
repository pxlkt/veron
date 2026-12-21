import { expect, test } from "bun:test";
import { PAGE_VIEW } from "../contract.ts";
import { CENTER, type Matrix, type Pair, Pose } from "../ui/geom.ts";
import { Headset, Page } from "./hands.ts";

/** A page this large, and what it is told of. */
function page([w, h]: Pair) {
  const [canvas, all] = [new EventTarget(), new EventTarget()];
  Object.assign(canvas, { clientWidth: w, clientHeight: h });
  Object.assign(globalThis, {
    window: all,
    addEventListener: all.addEventListener.bind(all),
  });
  const at = new Page(canvas as HTMLCanvasElement);
  const send = (to: EventTarget, type: string, what: object) =>
    to.dispatchEvent(Object.assign(new Event(type), what));
  return {
    at,
    point: (clientX: number, clientY: number) => send(canvas, "pointermove", { clientX, clientY }),
    key: (type: string, code: string) => send(all, type, { code }),
  };
}
const ahead = (m: Matrix) => Pose(m).axis(2).map((v) => -v);
test("a ray goes through its place on the page", () => {
  const { at, point } = page([1600, 800]);
  point(800, 400);
  expect(ahead(at.read(0, 0).sample.poses[1]!)[2]).toBeCloseTo(-1);
  point(1600, 0);
  const { head, sample } = at.read(0, 0);
  const [x, y, z] = ahead(sample.poses[1]!) as [number, number, number];
  expect(x / -z).toBeCloseTo(PAGE_VIEW * 2);
  expect(y / -z).toBeCloseTo(PAGE_VIEW);
  expect(Pose(head!).origin()).toEqual(CENTER);
});
test("keys turn the head while they are held", () => {
  const { at, key } = page([1600, 800]);
  key("keydown", "KeyD");
  at.read(0, 0.1);
  key("keyup", "KeyD");
  const [x] = ahead(at.read(0, 0.1).head!);
  expect(x).toBeGreaterThan(0.1);
  expect(ahead(at.read(0, 1).head!)[0]).toBe(x!);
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
