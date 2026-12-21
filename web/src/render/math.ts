//! Rigid 3x4 pose math and clip-space projection matching src/geom.rs and
//! src/scene.rs. Hot-path functions write into caller-supplied typed arrays so
//! rendering allocates nothing per frame.
import type { Matrix } from "../contract.ts";

export const PIXELS_PER_METER = 1200;
export const NEAR = 0.02;
export const STEP = 2e-4;
export const PROP_FLOOR = 0.45;
export const BEAM_WIDTH = 1 / 160;
export const TIP = 0.011;
export const TIP_LIFT = 0.1;

export type Fov = readonly [number, number, number, number];

export function pixels(size: readonly [number, number]): [number, number] {
  return [
    Math.max(1, Math.round(size[0] * PIXELS_PER_METER)),
    Math.max(1, Math.round(size[1] * PIXELS_PER_METER)),
  ];
}

/** `out = frame^-1 * pose` for rigid 3x4 transforms (12 floats, row-major). */
export function within(pose: Matrix, frame: Matrix, out: Float32Array): void {
  const ox = pose[0][3] - frame[0][3];
  const oy = pose[1][3] - frame[1][3];
  const oz = pose[2][3] - frame[2][3];
  for (let i = 0; i < 3; i++) {
    const fx = frame[0][i]!;
    const fy = frame[1][i]!;
    const fz = frame[2][i]!;
    const base = i * 4;
    out[base + 0] = fx * pose[0][0] + fy * pose[1][0] + fz * pose[2][0];
    out[base + 1] = fx * pose[0][1] + fy * pose[1][1] + fz * pose[2][1];
    out[base + 2] = fx * pose[0][2] + fy * pose[1][2] + fz * pose[2][2];
    out[base + 3] = fx * ox + fy * oy + fz * oz;
  }
}

/**
 * Computes the 4x4 row-major clip matrix taking `pose`'s local space to WebGL2
 * clip space (+Y up) for an eye at `viewPose` with tangents `fov = [l, r, t, b]`.
 * When `reversedZ` is true, depth runs from 1 at `NEAR` to 0 at infinity;
 * otherwise infinite-far OpenGL depth runs from -1 at `NEAR` to 1 at infinity.
 */
export function clipMatrix(
  viewPose: Matrix,
  fov: Fov,
  pose: Matrix,
  reversedZ: boolean,
  outClip: Float32Array,
  scratchSeen: Float32Array,
): void {
  within(pose, viewPose, scratchSeen);
  const l = fov[0];
  const r = fov[1];
  const t = fov[2];
  const b = fov[3];
  const x = 1 / (r - l);
  const y = 1 / (t - b);
  const px0 = 2 * x;
  const px2 = (r + l) * x;
  const py1 = 2 * y;
  const py2 = (t + b) * y;

  const s00 = scratchSeen[0]!, s01 = scratchSeen[1]!, s02 = scratchSeen[2]!, s03 = scratchSeen[3]!;
  const s10 = scratchSeen[4]!, s11 = scratchSeen[5]!, s12 = scratchSeen[6]!, s13 = scratchSeen[7]!;
  const s20 = scratchSeen[8]!, s21 = scratchSeen[9]!, s22 = scratchSeen[10]!, s23 = scratchSeen[11]!;

  // Row 0
  outClip[0] = px0 * s00 + px2 * s20;
  outClip[1] = px0 * s01 + px2 * s21;
  outClip[2] = px0 * s02 + px2 * s22;
  outClip[3] = px0 * s03 + px2 * s23;
  // Row 1 (+Y up in WebGL2 NDC)
  outClip[4] = py1 * s10 + py2 * s20;
  outClip[5] = py1 * s11 + py2 * s21;
  outClip[6] = py1 * s12 + py2 * s22;
  outClip[7] = py1 * s13 + py2 * s23;
  // Row 2
  if (reversedZ) {
    outClip[8] = 0;
    outClip[9] = 0;
    outClip[10] = 0;
    outClip[11] = NEAR;
  } else {
    outClip[8] = -s20;
    outClip[9] = -s21;
    outClip[10] = -s22;
    outClip[11] = -s23 - 2 * NEAR;
  }
  // Row 3
  outClip[12] = -s20;
  outClip[13] = -s21;
  outClip[14] = -s22;
  outClip[15] = -s23;
}

/**
 * Extracts `[l, r, t, b]` tangents from a column-major 4x4 WebGL projection
 * matrix (e.g. from `XRView.projectionMatrix`).
 */
export function tangentsFromProjection(
  m: Float32Array | readonly number[],
  out: Float32Array,
): void {
  const m00 = m[0]!;
  const m11 = m[5]!;
  const m20 = m[8]!;
  const m21 = m[9]!;
  // m00 = 2/(r-l), m20 = (r+l)/(r-l) => r = (1+m20)/m00, l = (m20-1)/m00
  // m11 = 2/(t-b), m21 = (t+b)/(t-b) => t = (1+m21)/m11, b = (m21-1)/m11
  out[0] = (m20 - 1) / m00;
  out[1] = (m20 + 1) / m00;
  out[2] = (m21 + 1) / m11;
  out[3] = (m21 - 1) / m11;
}

/** Converts a column-major 4x4 rigid transform into a row-major 3x4 `Matrix`. */
export function matrixFromColumnMajor(
  m: Float32Array | readonly number[],
  out: Matrix,
): void {
  out[0][0] = m[0]!; out[0][1] = m[4]!; out[0][2] = m[8]!;  out[0][3] = m[12]!;
  out[1][0] = m[1]!; out[1][1] = m[5]!; out[1][2] = m[9]!;  out[1][3] = m[13]!;
  out[2][0] = m[2]!; out[2][1] = m[6]!; out[2][2] = m[10]!; out[2][3] = m[14]!;
}

/** Builds a camera-facing ribbon matrix along `ray` of length `length` (src/geom.rs::beam). */
export function beamMatrix(
  ray: Matrix,
  length: number,
  eyeX: number,
  eyeY: number,
  eyeZ: number,
  out: Matrix,
): void {
  const yx = -ray[0][2];
  const yy = -ray[1][2];
  const yz = -ray[2][2];
  const tx = eyeX - ray[0][3];
  const ty = eyeY - ray[1][3];
  const tz = eyeZ - ray[2][3];
  // side = cross(y, toward)
  const sx = yy * tz - yz * ty;
  const sy = yz * tx - yx * tz;
  const sz = yx * ty - yy * tx;
  const len = Math.sqrt(sx * sx + sy * sy + sz * sz);
  let xx: number, xy: number, xz: number;
  if (len > 0.001) {
    xx = sx / len;
    xy = sy / len;
    xz = sz / len;
  } else {
    xx = ray[0][0];
    xy = ray[1][0];
    xz = ray[2][0];
  }
  // z = cross(x, y)
  const zx = xy * yz - xz * yy;
  const zy = xz * yx - xx * yz;
  const zz = xx * yy - xy * yx;
  const half = length * 0.5;
  out[0][0] = xx; out[0][1] = yx; out[0][2] = zx; out[0][3] = ray[0][3] + yx * half;
  out[1][0] = xy; out[1][1] = yy; out[1][2] = zy; out[1][3] = ray[1][3] + yy * half;
  out[2][0] = xz; out[2][1] = yz; out[2][2] = zz; out[2][3] = ray[2][3] + yz * half;
}

/** Writes the eye-facing laser tip pose at `ray * translate(0, 0, -length)` into `out`. */
export function tipMatrix(
  ray: Matrix,
  length: number,
  viewPose: Matrix,
  out: Matrix,
): void {
  out[0][0] = viewPose[0][0]; out[0][1] = viewPose[0][1]; out[0][2] = viewPose[0][2];
  out[1][0] = viewPose[1][0]; out[1][1] = viewPose[1][1]; out[1][2] = viewPose[1][2];
  out[2][0] = viewPose[2][0]; out[2][1] = viewPose[2][1]; out[2][2] = viewPose[2][2];
  out[0][3] = ray[0][3] - ray[0][2] * length;
  out[1][3] = ray[1][3] - ray[1][2] * length;
  out[2][3] = ray[2][3] - ray[2][2] * length;
}

export function distToOrigin(pose: Matrix, ex: number, ey: number, ez: number): number {
  const dx = pose[0][3] - ex;
  const dy = pose[1][3] - ey;
  const dz = pose[2][3] - ez;
  return Math.sqrt(dx * dx + dy * dy + dz * dz);
}

/**
 * Sets a column-major 4x4 projection matrix (for Three.js cameras) matching
 * `fov = [l, r, t, b]` and `reversedZ`.
 */
export function setThreeProjection(
  fov: Fov,
  reversedZ: boolean,
  outElements: number[] | Float32Array,
): void {
  const l = fov[0];
  const r = fov[1];
  const t = fov[2];
  const b = fov[3];
  const x = 1 / (r - l);
  const y = 1 / (t - b);
  outElements[0] = 2 * x; outElements[4] = 0;     outElements[8] = (r + l) * x;  outElements[12] = 0;
  outElements[1] = 0;     outElements[5] = 2 * y; outElements[9] = (t + b) * y;  outElements[13] = 0;
  if (reversedZ) {
    outElements[2] = 0; outElements[6] = 0; outElements[10] = 0;  outElements[14] = NEAR;
  } else {
    outElements[2] = 0; outElements[6] = 0; outElements[10] = -1; outElements[14] = -2 * NEAR;
  }
  outElements[3] = 0;     outElements[7] = 0;     outElements[11] = -1;          outElements[15] = 0;
}

export function matrixEquals(a: Matrix, b: Matrix): boolean {
  for (let i = 0; i < 3; i++) {
    const ra = a[i]!;
    const rb = b[i]!;
    if (ra[0] !== rb[0] || ra[1] !== rb[1] || ra[2] !== rb[2] || ra[3] !== rb[3]) {
      return false;
    }
  }
  return true;
}

export function copyMatrix(src: Matrix, dst: Matrix): void {
  for (let i = 0; i < 3; i++) {
    dst[i]![0] = src[i]![0];
    dst[i]![1] = src[i]![1];
    dst[i]![2] = src[i]![2];
    dst[i]![3] = src[i]![3];
  }
}

export function identityMatrix(): Matrix {
  return [
    [1, 0, 0, 0],
    [0, 1, 0, 0],
    [0, 0, 1, 0],
  ];
}
