import { describe, expect, test } from "bun:test";
import type { Matrix } from "../contract.ts";
import {
  NEAR,
  clipMatrix,
  identityMatrix,
  tangentsFromProjection,
  within,
} from "./math.ts";

function aimedEye(at: [number, number, number], yaw: number, pitch: number): Matrix {
  // Matches src/scene.rs::tests::eye(at, yaw, pitch): yaw right, then pitch up.
  const sy = Math.sin(-yaw), cy = Math.cos(-yaw);
  const sp = Math.sin(pitch), cp = Math.cos(pitch);
  // Turned around Y by -yaw: columns [cy, 0, -sy], [0, 1, 0], [sy, 0, cy]
  // Then pitch around local X by +pitch:
  // Y' = Y*cp + Z*sp, Z' = Z*cp - Y*sp
  return [
    [cy, sy * sp, sy * cp, at[0]],
    [0, cp, -sp, at[1]],
    [-sy, cy * sp, cy * cp, at[2]],
  ];
}

describe("render/math", () => {
  test("clipMatrix aligns solid points with eye.frag rays (both reversed-Z and standard-Z)", () => {
    const view = aimedEye([0.3, 1.6, -0.2], 0.4, 0.3);
    const fov = [-1.39, 1.25, 1.47, -1.46] as const;
    const clip = new Float32Array(16);
    const seen = new Float32Array(12);

    for (const reversedZ of [true, false]) {
      const depths: number[] = [];
      for (const local of [
        [0.1, 0.2, -0.5],
        [-0.4, -0.3, -1.0],
        [0, 0, -3.0],
      ] as const) {
        const at: Matrix = [
          [view[0][0], view[0][1], view[0][2], view[0][3] + view[0][0] * local[0] + view[0][1] * local[1] + view[0][2] * local[2]],
          [view[1][0], view[1][1], view[1][2], view[1][3] + view[1][0] * local[0] + view[1][1] * local[1] + view[1][2] * local[2]],
          [view[2][0], view[2][1], view[2][2], view[2][3] + view[2][0] * local[0] + view[2][1] * local[1] + view[2][2] * local[2]],
        ];
        clipMatrix(view, fov, at, reversedZ, clip, seen);
        const w = clip[15]!;
        // WebGL2 NDC: x in [-1, 1] left..right, y in [-1, 1] bottom..top
        const u = 0.5 + 0.5 * (clip[3]! / w);
        const vTop = 0.5 - 0.5 * (clip[7]! / w);
        depths.push(clip[11]! / w);

        const tx = fov[0] + (fov[1] - fov[0]) * u;
        const ty = fov[2] + (fov[3] - fov[2]) * vTop;
        const rx = view[0][0] * tx + view[0][1] * ty - view[0][2];
        const ry = view[1][0] * tx + view[1][1] * ty - view[1][2];
        const rz = view[2][0] * tx + view[2][1] * ty - view[2][2];
        const dx = at[0][3] - view[0][3];
        const dy = at[1][3] - view[1][3];
        const dz = at[2][3] - view[2][3];
        const cos = (rx * dx + ry * dy + rz * dz) / (Math.hypot(rx, ry, rz) * Math.hypot(dx, dy, dz));
        expect(cos).toBeGreaterThan(0.999999);
      }
      if (reversedZ) {
        expect(depths[0]!).toBeCloseTo(NEAR / 0.5, 5);
        expect(depths[0]!).toBeGreaterThan(depths[1]!);
        expect(depths[1]!).toBeGreaterThan(depths[2]!);
      } else {
        expect(depths[0]!).toBeLessThan(depths[1]!);
        expect(depths[1]!).toBeLessThan(depths[2]!);
      }
    }
  });

  test("tangentsFromProjection round-trips asymmetric frustum", () => {
    const [l, r, t, b] = [-1.39, 1.25, 1.47, -1.46];
    const x = 1 / (r - l), y = 1 / (t - b);
    const proj = new Float32Array([
      2 * x, 0, 0, 0,
      0, 2 * y, 0, 0,
      (r + l) * x, (t + b) * y, -1, -1,
      0, 0, -2 * NEAR, 0,
    ]);
    const out = new Float32Array(4);
    tangentsFromProjection(proj, out);
    expect(out[0]).toBeCloseTo(l, 5);
    expect(out[1]).toBeCloseTo(r, 5);
    expect(out[2]).toBeCloseTo(t, 5);
    expect(out[3]).toBeCloseTo(b, 5);
  });

  test("within computes rigid inverse composition", () => {
    const f = aimedEye([1, 2, 3], 0.5, -0.2);
    const out = new Float32Array(12);
    within(f, f, out);
    const id = identityMatrix();
    for (let r = 0; r < 3; r++) {
      for (let c = 0; c < 4; c++) {
        expect(out[r * 4 + c]!).toBeCloseTo(id[r]![c]!, 5);
      }
    }
  });
});
