import { expect, test } from "bun:test";
import { type Matrix, Pose, hit, sum, tenths } from "./geom.ts";

test("numbers are told as Rust tells them", () => {
  expect(tenths(sum(5.7, 0.45))).toBe("6.1");
  expect(tenths(5.25)).toBe("5.2");
  expect(tenths(sum(5.35, 0))).toBe("5.3");
  expect(tenths(5.75)).toBe("5.8");
  expect(tenths(5.5)).toBe("5.5");
});
const HERE: Matrix = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0]];
test("a curved screen is met where it stands", () => {
  const pose = Pose(HERE).translateLocal(0, 0, -3);
  const flat = hit({ pose, size: [4, 2], curve: 0 }, HERE)!;
  expect(flat[0]).toBeCloseTo(3);
  const curved = { pose, size: [4, 2] as [number, number], curve: 0.14 };
  expect(hit(curved, HERE)![0]).toBeCloseTo(3);
  // Its sides come nearer.
  const aside = Pose(HERE).translateLocal(1.5, 0, 0);
  expect(hit(curved, aside)![0]).toBeLessThan(3);
  expect(hit(curved, Pose(HERE).translateLocal(2.5, 0, 0))).toBeNull();
});
