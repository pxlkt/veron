//! Compares the browser renderer with veron's own Vulkan renders across every
//! room, every seat, times of day, lighting states, shifts, gaze angles,
//! ambient environments, glass blur and lasers.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import type { Environment, Matrix, Prop, World } from "../../src/contract.ts";
import { WORLDS } from "../../src/render/worlds.ts";
import { plan } from "../../src/ui/environment.ts";
import type { Point } from "../../src/ui/geom.ts";
import { worn } from "../../src/ui/walk.ts";
import {
  SCRATCH_DIR,
  assertGpu,
  blitScaled,
  compareImages,
  encodePng,
  launchHeadlessChrome,
  rendererFile,
  sideBySideRgba,
} from "../bench-chrome.ts";

const WEB = resolve(dirname(import.meta.path), "../..");
const ROOT = resolve(WEB, "..");
const PARITY_DIR = join(WEB, "parity", "rooms");

const MAX_MAE = 2.0;
/** The mean difference of the worst 16 x 16 patch: a missing lamp is lost in a view's average.
 *  The browser's smaller pictures cost up to 50 of it where metal glints. With
 *  lossless ones it was 15, and the least SSIM 0.984. */
const MAX_PATCH = 55;
const MIN_SSIM = 0.97;

function worstPatch(width: number, height: number, a: Uint8Array, b: Uint8Array) {
  const worst = { mean: 0, x: 0, y: 0 };
  for (let y = 0; y + 16 <= height; y += 16) {
    for (let x = 0; x + 16 <= width; x += 16) {
      let sum = 0;
      for (let v = y; v < y + 16; v++) {
        for (let u = x; u < x + 16; u++) {
          const o = (v * width + u) * 4;
          for (let c = 0; c < 3; c++) sum += Math.abs(a[o + c]! - b[o + c]!);
        }
      }
      const mean = sum / (16 * 16 * 3);
      if (mean > worst.mean) Object.assign(worst, { mean, x, y });
    }
  }
  return worst;
}

interface ParityViewSpec {
  name: string;
  size: [number, number];
  pose: Matrix;
  fov: [number, number, number, number];
  room: {
    world: World;
    part: number;
    time: number;
    amount: number;
    frame: Matrix;
    blink: number;
    drained: number;
    tide: number;
    /** Someone jumped into the pool there: x, z and how many seconds ago. */
    plunge?: [number, number, number];
  } | null;
  environment: Environment;
  previous: Environment;
  fade: number;
  shade: number;
  seconds: number;
  skyFrame: Matrix;
  glow: { center: [number, number]; extent: [number, number]; amount: number } | null;
  filmDivisor: number;
  screen: {
    pose: Matrix;
    size: [number, number];
    curve: number;
    alpha: number;
    inRoom: boolean;
  } | null;
  beams: Array<{ ray: Matrix; length: number }>;
  /** What of the room someone has on. */
  worn?: Prop[];
  glass: {
    pose: Matrix;
    size: [number, number];
    alpha: number;
    highlight: { rect: [number, number, number, number]; radius: number; amount: number } | null;
    word?: boolean;
  } | null;
  saveSideBySide?: boolean;
}

const LEVEL: Matrix = [
  [1, 0, 0, 0],
  [0, 1, 0, 0],
  [0, 0, 1, 0],
];

function poseAimed(origin: readonly [number, number, number], yaw: number, rise: number): Matrix {
  const s = Math.sin(yaw), c = Math.cos(yaw);
  const sr = Math.sin(rise), cr = Math.cos(rise);
  return [
    [c, -s * sr, -s * cr, origin[0]],
    [0, cr, -sr, origin[1]],
    [s, c * sr, c * cr, origin[2]],
  ];
}

function poseAbout(
  m: Matrix,
  pivot: readonly [number, number, number],
  axis: readonly [number, number, number],
  angle: number,
): Matrix {
  const sin = Math.sin(angle), cos = Math.cos(angle);
  const turn = (v: [number, number, number]): [number, number, number] => {
    const along = (axis[0] * v[0] + axis[1] * v[1] + axis[2] * v[2]) * (1 - cos);
    const sx = axis[1] * v[2] - axis[2] * v[1];
    const sy = axis[2] * v[0] - axis[0] * v[2];
    const sz = axis[0] * v[1] - axis[1] * v[0];
    return [
      v[0] * cos + sx * sin + axis[0] * along,
      v[1] * cos + sy * sin + axis[1] * along,
      v[2] * cos + sz * sin + axis[2] * along,
    ];
  };
  const c0 = turn([m[0][0], m[1][0], m[2][0]]);
  const c1 = turn([m[0][1], m[1][1], m[2][1]]);
  const c2 = turn([m[0][2], m[1][2], m[2][2]]);
  const arm = turn([m[0][3] - pivot[0], m[1][3] - pivot[1], m[2][3] - pivot[2]]);
  return [
    [c0[0], c1[0], c2[0], pivot[0] + arm[0]],
    [c0[1], c1[1], c2[1], pivot[1] + arm[1]],
    [c0[2], c1[2], c2[2], pivot[2] + arm[2]],
  ];
}

function screenPose(world: World, part: number): Matrix {
  const s = WORLDS[world].plan.parts[part]!.screen;
  const base = poseAimed(s.center, s.angles[0], s.angles[1]);
  const normal: [number, number, number] = [base[0][2], base[1][2], base[2][2]];
  return poseAbout(base, s.center, normal, s.angles[2]);
}

function eyePose(at: readonly [number, number, number], yaw: number, pitch: number): Matrix {
  // Matches src/scene.rs::tests::eye(at, yaw, pitch).
  const turned = poseAbout(LEVEL, [0, 0, 0], [0, 1, 0], -yaw);
  const xAxis: [number, number, number] = [turned[0][0], turned[1][0], turned[2][0]];
  const m = poseAbout(turned, [0, 0, 0], xAxis, pitch);
  m[0][3] = at[0];
  m[1][3] = at[1];
  m[2][3] = at[2];
  return m;
}

function translateLocal(m: Matrix, x: number, y: number, z: number): Matrix {
  return [
    [m[0][0], m[0][1], m[0][2], m[0][3] + m[0][0] * x + m[0][1] * y + m[0][2] * z],
    [m[1][0], m[1][1], m[1][2], m[1][3] + m[1][0] * x + m[1][1] * y + m[1][2] * z],
    [m[2][0], m[2][1], m[2][2], m[2][3] + m[2][0] * x + m[2][1] * y + m[2][2] * z],
  ];
}

function roomScreenSpec(world: World, part: number, alpha = 1) {
  const s = WORLDS[world].plan.parts[part]!.screen;
  return {
    pose: screenPose(world, part),
    size: [s.half[0] * 2, s.half[1] * 2] as [number, number],
    curve: 0,
    alpha,
    inRoom: true,
  };
}

function buildParityViews(): ParityViewSpec[] {
  const views: ParityViewSpec[] = [];
  const FULL: [number, number] = [1024, 640];
  const SWEEP: [number, number] = [1024, 640];
  const WIDE_FOV: [number, number, number, number] = [-1.25, 1.25, 0.78, -0.78];

  const addRoom = (
    name: string,
    world: World,
    opts: {
      seat?: number;
      /** Up from the seat, with their eyes here. */
      at?: [number, number, number];
      /** The part the film is on in, if it is not the seat's. */
      part?: number;
      yawOffset?: number;
      pitch?: number;
      shift?: [number, number, number];
      eyeOffset?: number;
      time?: number;
      shade?: number;
      glow?: number;
      filmDivisor?: number;
      blink?: number;
      drained?: number;
      tide?: number;
      plunge?: [number, number, number];
      /** Whoever has a tube on, by where their eyes are. */
      tubes?: Point[];
      amount?: number;
      env?: Environment;
      fov?: [number, number, number, number];
      size?: [number, number];
      glass?: boolean;
      /** Has the glass keep its color. */
      word?: boolean;
      saveSideBySide?: boolean;
    } = {},
  ) => {
    const info = WORLDS[world];
    const seatIdx = opts.seat ?? info.plan.home;
    const seat = info.plan.seats[seatIdx]!;
    const seatEye = opts.at ?? seat.eye;
    const part = opts.part ?? seat.part;
    const { screen } = info.plan.parts[seat.part]!;
    const baseYaw = screen.angles[0];
    // One that hangs overhead is looked up at.
    const basePitch = screen.angles[1] > 0.5 ? screen.angles[1] * 0.65 : -0.045;
    const yaw = baseYaw + (opts.yawOffset ?? 0);
    const pitch = opts.pitch ?? basePitch;
    const shift = opts.shift ?? [0, 0, 0];
    const at: [number, number, number] = [
      seatEye[0] + shift[0],
      seatEye[1] + shift[1],
      seatEye[2] + shift[2],
    ];
    let cam = eyePose(at, yaw, pitch);
    if (opts.eyeOffset) cam = translateLocal(cam, opts.eyeOffset, 0, 0);

    const glowAmount = opts.glow ?? 0.55;
    const blink = opts.blink ?? 0;
    const amount = opts.amount ?? 1;
    const filmDivisor = opts.filmDivisor ?? 1;
    const scr = filmDivisor > 0 ? roomScreenSpec(world, part, 1 - blink) : null;

    const glassSpec = opts.glass
      ? {
          pose: translateLocal(cam, 0, -0.22, -1.0),
          size: [0.58, 0.22] as [number, number],
          alpha: 1,
          highlight: {
            rect: [0.08, 0.35, 0.36, 0.45] as [number, number, number, number],
            radius: 0.12,
            amount: 0.28,
          },
          word: opts.word ?? false,
        }
      : null;

    const beams = opts.glass
      ? [{ ray: translateLocal(cam, 0.18, -0.28, -0.25), length: 0.78 }]
      : [];

    views.push({
      name,
      size: opts.size ?? FULL,
      pose: cam,
      fov: opts.fov ?? WIDE_FOV,
      room: {
        world,
        part,
        time: opts.time ?? (info.hasDaylight ? 1 : 0),
        amount,
        frame: LEVEL,
        blink,
        drained: opts.drained ?? 0,
        tide: opts.tide ?? 12,
        ...(opts.plunge && { plunge: opts.plunge }),
      },
      environment: opts.env ?? "Black",
      previous: opts.env ?? "Black",
      fade: 1,
      shade: opts.shade ?? 0.36,
      seconds: 12,
      skyFrame: LEVEL,
      glow: glowAmount > 0 ? { center: [0.5, 0.5], extent: [0.22, 0.22], amount: glowAmount } : null,
      filmDivisor,
      screen: scr,
      beams,
      worn: (opts.tubes ?? []).map((eyes) => ({
        world,
        item: 0,
        pose: worn(plan(world).ground, eyes, 1, opts.tide ?? 12),
      })),
      glass: glassSpec,
      saveSideBySide: opts.saveSideBySide ?? true,
    });
  };

  // --- 1. The Marquee (Cinema) ---
  addRoom("cinema-home-bright", "Cinema", { eyeOffset: -0.032 });
  addRoom("cinema-home-right-eye", "Cinema", { eyeOffset: 0.032 });
  addRoom("cinema-home-dark", "Cinema", { filmDivisor: 18 });
  addRoom("cinema-home-lights-on", "Cinema", { shade: 0.78 });
  addRoom("cinema-home-glow-off", "Cinema", { glow: 0 });
  addRoom("cinema-home-shift20cm", "Cinema", { shift: [0.16, -0.08, 0.09] });
  addRoom("cinema-home-feet", "Cinema", { pitch: -1.05 });
  addRoom("cinema-home-behind", "Cinema", { yawOffset: Math.PI, pitch: -0.04 });
  addRoom("cinema-home-ceiling", "Cinema", { pitch: 1.32 });
  addRoom("cinema-blink", "Cinema", { blink: 0.5 });
  addRoom("cinema-glass-laser", "Cinema", { glass: true });
  addRoom("cinema-fade-orrery", "Cinema", { amount: 0.5, env: "Orrery" });

  // All 96 Cinema seats!
  for (let i = 0; i < WORLDS.Cinema.plan.seats.length; i++) {
    const s = WORLDS.Cinema.plan.seats[i]!;
    addRoom(`cinema-seat-${s.row}${s.number}`, "Cinema", {
      seat: i,
      size: SWEEP,
      saveSideBySide: i === 0 || i === 11 || i === 89 || i === 95,
    });
  }

  // --- 2. The penthouse, from the seats of each of its parts ---
  const parts = ["deck", "living", "bed"];
  for (const [i, { part }] of WORLDS.Penthouse.plan.seats.entries()) {
    for (const [time, label] of ["day", "sunset", "night"].entries())
      addRoom(`${parts[part]}-seat${(i % 3) + 1}-${label}`, "Penthouse", { seat: i, time });
  }
  for (const [part, name] of parts.entries()) {
    const seat = 3 * part + 1;
    addRoom(`${name}-home-mid-day-sunset`, "Penthouse", { seat, time: 0.45 });
    addRoom(`${name}-home-mid-sunset-night`, "Penthouse", { seat, time: 1.55 });
    addRoom(`${name}-home-night-dark`, "Penthouse", { seat, time: 2, filmDivisor: 18 });
    addRoom(`${name}-home-night-lights-on`, "Penthouse", { seat, time: 2, shade: 0.78 });
    addRoom(`${name}-home-night-glow-off`, "Penthouse", { seat, time: 2, glow: 0 });
    addRoom(`${name}-home-left-eye`, "Penthouse", { seat, time: 2, eyeOffset: -0.032 });
    addRoom(`${name}-home-right-eye`, "Penthouse", { seat, time: 2, eyeOffset: 0.032 });
    addRoom(`${name}-home-shift20cm`, "Penthouse", { seat, time: 1, shift: [0.16, 0.08, -0.07] });
    addRoom(`${name}-home-feet`, "Penthouse", { seat, time: 1, pitch: name === "bed" ? -0.58 : -1.05 });
    addRoom(`${name}-home-behind`, "Penthouse", { seat, time: 2, yawOffset: Math.PI, pitch: -0.06 });
  }
  addRoom("deck-city-night", "Penthouse", {
    time: 2,
    yawOffset: -0.58,
    pitch: -0.05,
    fov: [-0.72, 0.72, 0.45, -0.45],
  });
  addRoom("deck-glass-panel", "Penthouse", { time: 1, glass: true });
  // Walking about: in from the deck and out again, and from room to room.
  for (const [time, label] of ["day", "sunset", "night"].entries()) {
    addRoom(`walk-deck-to-glass-${label}`, "Penthouse", { at: [-0.9, 0.6, 2.3], yawOffset: Math.PI, time });
    addRoom(`walk-at-the-door-${label}`, "Penthouse", { at: [-2, 0.6, 4], part: 1, yawOffset: Math.PI + 0.5, time });
    addRoom(`walk-living-to-deck-${label}`, "Penthouse", { at: [-1.2, 0.6, 7.6], part: 1, yawOffset: -0.2, time });
    addRoom(`walk-bed-to-living-${label}`, "Penthouse", { at: [2.5, 0.6, 8.6], part: 2, yawOffset: -1.4, time });
  }

  // --- 3. Stillwater ---
  for (let i = 0; i < WORLDS.Lake.plan.seats.length; i++) {
    addRoom(`lake-seat${i + 1}-day`, "Lake", { seat: i, time: 0 });
    addRoom(`lake-seat${i + 1}-sunset`, "Lake", { seat: i, time: 1 });
    addRoom(`lake-seat${i + 1}-night`, "Lake", { seat: i, time: 2 });
  }
  addRoom("lake-home-mid-day-sunset", "Lake", { time: 0.45 });
  addRoom("lake-home-mid-sunset-night", "Lake", { time: 1.55 });
  addRoom("lake-home-night-dark", "Lake", { time: 2, filmDivisor: 18 });
  addRoom("lake-home-night-no-film", "Lake", { time: 2, filmDivisor: 0 });
  addRoom("lake-home-night-lights-on", "Lake", { time: 2, shade: 0.78 });
  addRoom("lake-home-night-glow-off", "Lake", { time: 2, glow: 0 });
  addRoom("lake-home-shift20cm", "Lake", { time: 1, shift: [0.18, 0.06, -0.06] });
  addRoom("lake-home-feet", "Lake", { time: 1, pitch: -1.1 });
  addRoom("lake-home-water", "Lake", { time: 2, pitch: -0.3 });
  addRoom("lake-home-up", "Lake", { time: 2, pitch: 1.2 });
  addRoom("lake-home-behind", "Lake", { time: 2, yawOffset: Math.PI, pitch: -0.06 });
  addRoom("lake-home-left", "Lake", { time: 1, yawOffset: -1.3, pitch: 0.05 });
  addRoom("lake-home-right", "Lake", { time: 2, yawOffset: 1.3, pitch: -0.1 });
  addRoom("lake-home-right-eye", "Lake", { time: 2, eyeOffset: 0.032 });
  addRoom("lake-blink", "Lake", { time: 2, blink: 0.5 });
  // The cabin, from the jetty, its porch and within.
  for (const [i, label] of ["day", "sunset", "night"].entries()) {
    addRoom(`lake-cabin-${label}`, "Lake", { time: i, at: [0.3, 1.05, 26], yawOffset: Math.PI, pitch: 0.05 });
    addRoom(`lake-room-${label}`, "Lake", { time: i, at: [0.1, 1.1, 37.2], yawOffset: Math.PI, pitch: -0.1 });
  }
  addRoom("lake-porch", "Lake", { time: 2, shade: 0.78, at: [-2.9, 1.05, 34.9], yawOffset: 2.1, pitch: -0.18 });
  addRoom("lake-room-out", "Lake", { time: 1, at: [0.2, 1.1, 42.2], pitch: -0.05 });
  addRoom("lake-room-stove", "Lake", { time: 2, shade: 0.78, at: [-1.4, 1.1, 39.9], yawOffset: 1.35, pitch: -0.2 });
  // Boards from below, and the deck from the water with most of the color gone.
  addRoom("lake-under", "Lake", { time: 1, at: [2.2, -0.9, 7.4], pitch: 0.1 });
  addRoom("lake-falls", "Lake", { time: 1, at: [2.4, -2.5, -4.2], yawOffset: Math.PI, pitch: 0.2, drained: 0.7 });
  addRoom("lake-drained", "Lake", { time: 0, glass: true, drained: 1 });
  addRoom("lake-word", "Lake", { time: 1, glass: true, word: true, drained: 1 });
  addRoom("lake-glass-laser", "Lake", { time: 2, glass: true });

  // --- 4. The wave pool ---
  for (const [i, { row, number }] of WORLDS.WavePool.plan.seats.entries())
    addRoom(`pool-seat-${row}${number}`, "WavePool", { seat: i, time: i % 3, tide: 5 * i });
  for (const [time, label] of ["day", "sunset", "night"].entries()) {
    addRoom(`pool-home-${label}`, "WavePool", { time, tide: 1 });
    addRoom(`pool-home-dark-${label}`, "WavePool", { time, filmDivisor: 18, tide: 3 });
    addRoom(`pool-home-lights-on-${label}`, "WavePool", { time, shade: 0.78, tide: 2 });
    // Afloat, on a crest and between two, and from the far wall to the beach.
    addRoom(`pool-crest-${label}`, "WavePool", { time, at: [0.4, 0.8, -4], pitch: -0.1, tide: 0 });
    addRoom(`pool-trough-${label}`, "WavePool", { time, at: [-2, 0.3, -7], yawOffset: 0.8, pitch: 0, tide: 26 });
    addRoom(`pool-beach-${label}`, "WavePool", { time, at: [2, 0.6, -12], yawOffset: Math.PI, pitch: -0.1, tide: 7 });
    addRoom(`pool-down-${label}`, "WavePool", { time, at: [0, 1.6, 3], pitch: -0.9, tide: 1.5 });
  }
  for (const [time, label] of ["day", "sunset", "night"].entries()) {
    const at: Point = [0.4, 0.8, -4];
    const tubes: Point[] = [at, [1.8, 0.6, -6.5], [-2.2, 0.7, -8]];
    addRoom(`pool-afloat-${label}`, "WavePool", { time, at, pitch: -0.3, tide: 9, tubes });
  }
  // Someone jumped in: the crown, what falls back, and rings along the walls.
  for (const [i, [ago, label]] of ([[0.1, "crown"], [0.45, "drops"], [1.6, "rings"]] as const).entries())
    addRoom(`pool-splash-${label}`, "WavePool", {
      time: i,
      at: [-2.2, 1.4, -4.6],
      yawOffset: 0.75,
      pitch: -0.35,
      tide: 3 * i,
      plunge: [0, -7, ago],
    });
  const turned = Math.PI / 2;
  // The diner and the shop, and the film on every screen from wherever that is.
  for (const [time, label] of ["day", "sunset", "night"].entries()) {
    addRoom(`diner-${label}`, "WavePool", { time, part: 1, at: [17, 1.98, -9], yawOffset: turned, pitch: 0 });
    addRoom(`shop-${label}`, "WavePool", { time, part: 2, at: [16.6, 1.9, 3.4], yawOffset: turned, pitch: 0 });
  }
  addRoom("diner-booths", "WavePool", { time: 0, part: 1, shade: 0.78, at: [20.5, 1.9, -4], yawOffset: 0.4, pitch: -0.1 });
  addRoom("diner-bar", "WavePool", { time: 2, part: 1, at: [23, 1.9, -14], yawOffset: 2.6, pitch: -0.15 });
  addRoom("diner-menu", "WavePool", { time: 1, part: 1, at: [22.6, 2.1, -6], yawOffset: turned, pitch: 0.15 });
  addRoom("shop-shelves", "WavePool", { time: 1, part: 2, at: [17, 1.9, 0], yawOffset: 0.6, pitch: -0.1 });
  addRoom("shop-dark", "WavePool", { time: 2, part: 2, filmDivisor: 18, at: [20, 1.9, 2], yawOffset: 0.9, pitch: -0.1 });
  addRoom("pool-into-diner", "WavePool", { time: 0, at: [13, 1.9, -8], yawOffset: turned, pitch: 0 });
  addRoom("pool-tubes", "WavePool", { time: 0, at: [-7, 2, 6], yawOffset: -1.4, pitch: -0.3 });
  addRoom("pool-left-eye", "WavePool", { time: 1, eyeOffset: -0.032 });
  addRoom("pool-glow-off", "WavePool", { time: 2, glow: 0 });
  addRoom("pool-ceiling", "WavePool", { time: 0, pitch: 1.2 });
  addRoom("pool-blink", "WavePool", { time: 1, blink: 0.5 });
  addRoom("pool-drained", "WavePool", { time: 1, drained: 0.7 });

  // --- 5. Ambient Environments, Curved Screen & Cross-fade ---
  const camOrigin = eyePose([0, 1.45, 0], 0, 0);
  const ambScreen = {
    pose: poseAimed([0, 1.79, -3.2], 0, 0),
    size: [5.5, 5.5 * 9 / 16] as [number, number],
    curve: 50 / 360,
    alpha: 1,
    inRoom: false,
  };
  for (const env of ["Sclimmer", "Undertow", "Orrery", "Lanterns"] as const) {
    views.push({
      name: `env-${env.toLowerCase()}`,
      size: FULL,
      pose: camOrigin,
      fov: WIDE_FOV,
      room: null,
      environment: env,
      previous: env,
      fade: 1,
      shade: 0.78,
      seconds: 18,
      skyFrame: LEVEL,
      glow: { center: [0.5, 0.46], extent: [0.28, 0.25], amount: 0.55 },
      filmDivisor: 1,
      screen: ambScreen,
      beams: [],
      glass: {
        pose: translateLocal(camOrigin, 0, -0.35, -1.0),
        size: [0.6, 0.2] as [number, number],
        alpha: 1,
        highlight: null,
      },
      saveSideBySide: true,
    });
  }
  views.push({
    name: "env-crossfade",
    size: FULL,
    pose: camOrigin,
    fov: WIDE_FOV,
    room: null,
    environment: "Lanterns",
    previous: "Sclimmer",
    fade: 0.45,
    shade: 0.6,
    seconds: 24,
    skyFrame: LEVEL,
    glow: { center: [0.5, 0.46], extent: [0.28, 0.25], amount: 0.4 },
    filmDivisor: 1,
    screen: ambScreen,
    beams: [],
    glass: null,
    saveSideBySide: true,
  });

  return views;
}

/** What veron's own renders are made from. */
function rendererSources(): string {
  const hash = createHash("sha256");
  const kinds = [
    "rooms/**/*.*",
    "src/*.{frag,vert,comp,glsl}",
    "src/{scene,vulkan,environment}.rs",
    "src/{vulkan,environment}/**/*.rs",
  ];
  for (const file of kinds.flatMap((k) => [...new Bun.Glob(k).scanSync({ cwd: ROOT })]).sort()) {
    hash.update(file).update(readFileSync(join(ROOT, file)));
  }
  return hash.digest("hex");
}

/** Ensures Vulkan reference renders exist in scratchpad for `views`. */
async function ensureVulkanRefs(views: ParityViewSpec[]): Promise<string> {
  const specJson = JSON.stringify(views);
  const hash = createHash("sha256").update(specJson).digest("hex").slice(0, 16);
  const refDir = join(SCRATCH_DIR, `vk-refs-${hash}`);
  const specFile = join(refDir, "spec.json");
  const stampFile = join(refDir, "sources");
  const sources = rendererSources();
  const allPresent =
    existsSync(stampFile) &&
    readFileSync(stampFile, "utf8") === sources &&
    views.every((v) => existsSync(join(refDir, `${v.name}.rgba`)));

  if (allPresent) {
    return refDir;
  }

  mkdirSync(refDir, { recursive: true });
  writeFileSync(specFile, specJson);
  console.log(`Rendering ${views.length} Vulkan reference views from veron...`);
  const t0 = performance.now();
  const proc = Bun.spawn(
    [
      "cargo",
      "test",
      "--bin",
      "veron",
      "environment::world::export::render_web_parity",
      "--",
      "--ignored",
      "--exact",
    ],
    {
      cwd: ROOT,
      env: {
        ...process.env,
        VERON_PARITY_SPEC: specFile,
        VERON_PARITY_OUT: refDir,
      },
      stdout: "inherit",
      stderr: "inherit",
    },
  );
  const code = await proc.exited;
  if (code !== 0) {
    throw new Error(`Vulkan parity reference render failed (code ${code})`);
  }
  writeFileSync(stampFile, sources);
  console.log(`Vulkan references ready in ${((performance.now() - t0) / 1000).toFixed(1)}s.`);
  return refDir;
}

async function bundleRenderer(): Promise<string> {
  const built = await Bun.build({
    entrypoints: [join(WEB, "scripts/parity/stage.ts")],
    target: "browser",
    format: "esm",
    minify: false,
  });
  if (!built.success) {
    throw new Error(
      `Failed to bundle renderer: ${built.logs.map((l) => l.message).join("\n")}`,
    );
  }
  return built.outputs[0]!.text();
}

export async function parity(): Promise<boolean> {
  mkdirSync(PARITY_DIR, { recursive: true });
  const views = buildParityViews();
  const refDir = await ensureVulkanRefs(views);
  const rendererJs = await bundleRenderer();

  const captured = new Map<string, Uint8Array>();

  const html = `<!doctype html><html><body style="margin:0;background:#000">
<canvas id="c" width="1024" height="640"></canvas>
<script type="module">
import { createRenderer, WORLDS, plunge } from "/renderer.js";
const plunged = ({ world, tide, plunge: [x, z, ago] }) => plunge(WORLDS[world].plan.ground, [x, z], tide, ago);
try {

const canvas = document.getElementById("c");
const renderer = createRenderer(canvas);
renderer.setStaticCanvasMode(true);

const gl = renderer.gl;
const dbg = gl.getExtension("WEBGL_debug_renderer_info");
const unmasked = dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : null;

function makeFilmCanvas(divisor) {
  const c = document.createElement("canvas");
  c.width = 1600;
  c.height = 900;
  const ctx = c.getContext("2d");
  const img = ctx.createImageData(1600, 900);
  const d = img.data;
  const r0 = Math.floor(255 / divisor), g0 = Math.floor(120 / divisor), b0 = Math.floor(20 / divisor);
  const r1 = Math.floor(25 / divisor), g1 = Math.floor(160 / divisor), b1 = Math.floor(255 / divisor);
  for (let y = 0; y < 900; y++) {
    for (let x = 0; x < 1600; x++) {
      const i = (y * 1600 + x) * 4;
      if (x < 800) { d[i] = r0; d[i+1] = g0; d[i+2] = b0; d[i+3] = 255; }
      else { d[i] = r1; d[i+1] = g1; d[i+2] = b1; d[i+3] = 255; }
    }
  }
  ctx.putImageData(img, 0, 0);
  return c;
}

const filmCanvases = new Map();
function getFilm(divisor) {
  if (divisor === 0) return null;
  let c = filmCanvases.get(divisor);
  if (!c) { c = makeFilmCanvas(divisor); filmCanvases.set(divisor, c); }
  return c;
}

function drawGlassInk(ctx) {
  const w = ctx.canvas.width, h = ctx.canvas.height;
  const mx = Math.floor(w / 16), my = Math.floor(h / 10);
  const hdrH = Math.floor(h / 6), hdrMx = mx + Math.floor(w / 12);
  // Straight RGBA matching Veron's premultiplied [14, 15, 20, 136] => rgb(26, 28, 38) a=136/255
  ctx.fillStyle = "rgba(26, 28, 38, " + (136 / 255) + ")";
  ctx.fillRect(mx, my, w - 2 * mx, h - 2 * my);
  ctx.fillStyle = "rgb(240, 244, 250)";
  ctx.fillRect(hdrMx, my, w - 2 * hdrMx, hdrH);
}

window.__parity = {
  unmasked,
  async prepareAll() {
    await Promise.all(["Cinema", "Penthouse", "Lake", "WavePool"].map((w) => renderer.prepare(w)));
  },
  async renderAll(views) {
    for (const v of views) {
      renderer.resize(v.size[0], v.size[1], 1);
      const pic = getFilm(v.filmDivisor);
      const surfaces = v.glass ? [{
        key: "parity-glass-" + v.name,
        place: { pose: v.glass.pose, size: v.glass.size, curve: 0 },
        alpha: v.glass.alpha,
        revision: "v1",
        draw: drawGlassInk,
        order: 0,
        highlight: v.glass.highlight,
        word: v.glass.word,
      }] : [];
      const frame = {
        sky: {
          room: v.room,
          environment: v.environment,
          previous: v.previous,
          fade: v.fade,
          shade: v.shade,
          glow: v.glow,
          seconds: v.seconds,
          frame: v.skyFrame,
        },
        screen: v.screen ? {
          picture: pic,
          place: { pose: v.screen.pose, size: v.screen.size, curve: v.screen.curve },
          alpha: v.screen.alpha,
        } : null,
        surfaces,
        beams: v.beams,
        worn: (v.worn ?? []).map((w) => ({ world: v.room.world, item: w.item, pose: w.pose })),
        splash: v.room?.plunge ? plunged(v.room) : null,
      };
      renderer.renderView(frame, v.pose, v.fov, true);
      const rgba = renderer.readPixels();
      const resp = await fetch("/upload/" + encodeURIComponent(v.name), {
        method: "POST",
        body: rgba,
      });
      if (!resp.ok) throw new Error("upload failed " + v.name);
    }
    return views.length;
  },

  async verifyRuntimeChecks(cinemaView, livingView) {
    const makeFrame = (v, pic) => ({
      sky: {
        room: v.room,
        environment: v.environment,
        previous: v.previous,
        fade: v.fade,
        shade: v.shade,
        glow: v.glow,
        seconds: v.seconds,
        frame: v.skyFrame,
      },
      screen: v.screen ? {
        picture: pic,
        place: { pose: v.screen.pose, size: v.screen.size, curve: v.screen.curve },
        alpha: v.screen.alpha,
      } : null,
      surfaces: [{
        key: "xr-ui-panel",
        place: {
          pose: [
            [1, 0, 0, v.pose[0][3]],
            [0, 1, 0, v.pose[1][3] - 0.32],
            [0, 0, 1, v.pose[2][3] - 1.0],
          ],
          size: [0.56, 0.22],
          curve: 0,
        },
        alpha: 1,
        revision: "xr-v1",
        draw: drawGlassInk,
        order: 0,
        highlight: null,
      }],
      beams: [],
    });

    const statsForEye = (rgba, w, h) => {
      // Sample center film box [35%..65% x, 28%..56% y] and outer room bands (left/right/top).
      let scrSum = 0, scrN = 0, roomSum = 0, roomN = 0;
      let scrR = 0, scrG = 0, scrB = 0;
      for (let y = 0; y < h; y++) {
        const fy = y / h;
        for (let x = 0; x < w; x++) {
          const fx = x / w;
          const o = (y * w + x) * 4;
          const r = rgba[o], g = rgba[o + 1], b = rgba[o + 2];
          const luma = 0.299 * r + 0.587 * g + 0.114 * b;
          if (fx >= 0.35 && fx <= 0.65 && fy >= 0.28 && fy <= 0.56) {
            scrSum += luma; scrR += r; scrG += g; scrB += b; scrN++;
          } else if (fx < 0.14 || fx > 0.86 || fy < 0.14) {
            roomSum += luma; roomN++;
          }
        }
      }
      return {
        screenMean: scrSum / Math.max(1, scrN),
        screenRgb: [scrR / Math.max(1, scrN), scrG / Math.max(1, scrN), scrB / Math.max(1, scrN)],
        roomMean: roomSum / Math.max(1, roomN),
      };
    };

    const meanAbsDiff = (a, b) => {
      let s = 0;
      for (let i = 0; i < a.length; i += 4) {
        s += Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]);
      }
      return s / ((a.length / 4) * 3);
    };

    const flipY = (raw, w, h) => {
      const out = new Uint8Array(w * h * 4);
      const stride = w * 4;
      for (let y = 0; y < h; y++) {
        out.set(raw.subarray((h - 1 - y) * stride, (h - y) * stride), y * stride);
      }
      return out;
    };

    const makeProj = (l, r, t, b, near = 0.05) => {
      const m = new Float32Array(16);
      m[0] = 2 / (r - l);
      m[5] = 2 / (t - b);
      m[8] = (r + l) / (r - l);
      m[9] = (t + b) / (t - b);
      m[10] = -1;
      m[11] = -1;
      m[14] = -2 * near;
      return m;
    };

    const colMajorPose = (m) => new Float32Array([
      m[0][0], m[1][0], m[2][0], 0,
      m[0][1], m[1][1], m[2][1], 0,
      m[0][2], m[1][2], m[2][2], 0,
      m[0][3], m[1][3], m[2][3], 1,
    ]);

    const shiftPose = (m, dx) => [
      [m[0][0], m[0][1], m[0][2], m[0][3] + m[0][0] * dx],
      [m[1][0], m[1][1], m[1][2], m[1][3] + m[1][0] * dx],
      [m[2][0], m[2][1], m[2][2], m[2][3] + m[2][0] * dx],
    ];

    // --- 1A. Emulated Quest 3 WebXR (XRWebGLLayer + iwer/layers-polyfill _requestAnimationFrame) ---
    const eyeW = 512, eyeH = 640;
    renderer.resize(eyeW * 2, eyeH, 1);
    const origXRWebGLLayer = globalThis.XRWebGLLayer;
    const origXRWebGLBinding = globalThis.XRWebGLBinding;
    const origMakeXRCompatible = gl.makeXRCompatible;
    gl.makeXRCompatible = async () => {};

    const leftView = {
      eye: "left",
      transform: { matrix: colMajorPose(shiftPose(cinemaView.pose, -0.032)) },
      projectionMatrix: makeProj(-1.05, 0.95, 1.0, -1.0),
    };
    const rightView = {
      eye: "right",
      transform: { matrix: colMajorPose(shiftPose(cinemaView.pose, 0.032)) },
      projectionMatrix: makeProj(-0.95, 1.05, 1.0, -1.0),
    };

    let xrBaseLayerCheck;
    try {
      globalThis.XRWebGLBinding = undefined;
      globalThis.XRWebGLLayer = class MockXRWebGLLayer {
        constructor(_session, _gl, _init) {
          this.framebuffer = null;
          this.framebufferWidth = eyeW * 2;
          this.framebufferHeight = eyeH;
        }
        getViewport(view) {
          return view.eye === "left"
            ? { x: 0, y: 0, width: eyeW, height: eyeH }
            : { x: eyeW, y: 0, width: eyeW, height: eyeH };
        }
      };

      let pendingCb = null;
      const mockBaseSession = {
        environmentBlendMode: "opaque",
        inputSources: [],
        async requestReferenceSpace() { return {}; },
        updateRenderState() {},
        addEventListener() {},
        removeEventListener() {},
        requestAnimationFrame() {
          throw new Error("should use _requestAnimationFrame when webxr-layers-polyfill is active");
        },
        _requestAnimationFrame(cb) { pendingCb = cb; return 1; },
        cancelAnimationFrame() { pendingCb = null; },
      };

      const xrFrameObj = {
        getViewerPose() { return { views: [leftView, rightView] }; },
        getPose() { return null; },
      };

      await renderer.present(mockBaseSession);
      const f = makeFrame(cinemaView, getFilm(1));
      renderer.render(f, cinemaView.pose);
      if (!pendingCb) throw new Error("XRWebGLLayer session did not schedule _requestAnimationFrame");
      const cb = pendingCb;
      pendingCb = null;
      cb(16, xrFrameObj);
      gl.finish();

      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      const rawL = new Uint8Array(eyeW * eyeH * 4);
      const rawR = new Uint8Array(eyeW * eyeH * 4);
      gl.readPixels(0, 0, eyeW, eyeH, gl.RGBA, gl.UNSIGNED_BYTE, rawL);
      gl.readPixels(eyeW, 0, eyeW, eyeH, gl.RGBA, gl.UNSIGNED_BYTE, rawR);
      const imgL = flipY(rawL, eyeW, eyeH);
      const imgR = flipY(rawR, eyeW, eyeH);
      const err = gl.getError();
      const sL = statsForEye(imgL, eyeW, eyeH);
      const sR = statsForEye(imgR, eyeW, eyeH);
      const parallax = meanAbsDiff(imgL, imgR);
      // The same once all color is gone, in the eye that is off the corner.
      f.sky = { ...f.sky, room: { ...f.sky.room, drained: 1 } };
      renderer.render(f, cinemaView.pose);
      pendingCb(32, xrFrameObj);
      gl.finish();
      gl.bindFramebuffer(gl.FRAMEBUFFER, null);
      gl.readPixels(eyeW, 0, eyeW, eyeH, gl.RGBA, gl.UNSIGNED_BYTE, rawR);
      const gray = imgR.slice();
      for (let i = 0; i < gray.length; i += 4) {
        const y = (0.299 * gray[i] + 0.587 * gray[i + 1] + 0.114 * gray[i + 2]) / 255;
        gray[i] = gray[i + 1] = gray[i + 2] = Math.round(255 * y * (0.7 + 0.3 * y));
      }
      const drained = meanAbsDiff(gray, flipY(rawR, eyeW, eyeH));
      xrBaseLayerCheck = {
        drained,
        left: sL,
        right: sR,
        parallax,
        glError: err,
        pass:
          err === 0 &&
          sL.screenMean > 60 && sR.screenMean > 60 &&
          sL.roomMean > 8 && sR.roomMean > 8 &&
          drained < 1 && gl.getError() === 0 &&
          parallax > 1.0,
      };
      await renderer.present(null);
    } finally {
      globalThis.XRWebGLLayer = origXRWebGLLayer;
      globalThis.XRWebGLBinding = origXRWebGLBinding;
    }

    // --- 1B. Native WebXR Projection Layer (XRWebGLBinding + RGBA8 + D24 textures) ---
    let xrProjLayerCheck;
    const makeTex = (internalFmt, fmt, type) => {
      const t = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.NEAREST);
      gl.texImage2D(gl.TEXTURE_2D, 0, internalFmt, eyeW, eyeH, 0, fmt, type, null);
      gl.bindTexture(gl.TEXTURE_2D, null);
      return t;
    };
    const colL = makeTex(gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE);
    const colR = makeTex(gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE);
    const depL = makeTex(gl.DEPTH_COMPONENT24, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT);
    const depR = makeTex(gl.DEPTH_COMPONENT24, gl.DEPTH_COMPONENT, gl.UNSIGNED_INT);
    const readFbo = gl.createFramebuffer();
    try {
      globalThis.XRWebGLBinding = class MockXRWebGLBinding {
        createProjectionLayer() { return { fixedFoveation: 0 }; }
        getViewSubImage(_layer, view) {
          return {
            colorTexture: view.eye === "left" ? colL : colR,
            depthStencilTexture: view.eye === "left" ? depL : depR,
            viewport: { x: 0, y: 0, width: eyeW, height: eyeH },
          };
        }
      };
      let pendingCb = null;
      const mockProjSession = {
        environmentBlendMode: "opaque",
        inputSources: [],
        async requestReferenceSpace() { return {}; },
        updateRenderState() {},
        addEventListener() {},
        removeEventListener() {},
        requestAnimationFrame(cb) { pendingCb = cb; return 1; },
        cancelAnimationFrame() { pendingCb = null; },
      };
      const xrFrameObj = {
        getViewerPose() { return { views: [leftView, rightView] }; },
        getPose() { return null; },
      };
      await renderer.present(mockProjSession);
      renderer.render(makeFrame(cinemaView, getFilm(1)), cinemaView.pose);
      if (!pendingCb) throw new Error("XRProjectionLayer session did not schedule rAF");
      const cb = pendingCb;
      pendingCb = null;
      cb(16, xrFrameObj);
      gl.finish();

      const readTex = (tex) => {
        gl.bindFramebuffer(gl.FRAMEBUFFER, readFbo);
        gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
        const raw = new Uint8Array(eyeW * eyeH * 4);
        gl.readPixels(0, 0, eyeW, eyeH, gl.RGBA, gl.UNSIGNED_BYTE, raw);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        return flipY(raw, eyeW, eyeH);
      };
      const imgL = readTex(colL);
      const imgR = readTex(colR);
      const err = gl.getError();
      const sL = statsForEye(imgL, eyeW, eyeH);
      const sR = statsForEye(imgR, eyeW, eyeH);
      const parallax = meanAbsDiff(imgL, imgR);
      xrProjLayerCheck = {
        left: sL,
        right: sR,
        parallax,
        glError: err,
        pass:
          err === 0 &&
          sL.screenMean > 60 && sR.screenMean > 60 &&
          sL.roomMean > 8 && sR.roomMean > 8 &&
          parallax > 1.0,
      };
      await renderer.present(null);
    } finally {
      globalThis.XRWebGLBinding = origXRWebGLBinding;
      gl.makeXRCompatible = origMakeXRCompatible;
      gl.deleteFramebuffer(readFbo);
      gl.deleteTexture(colL);
      gl.deleteTexture(colR);
      gl.deleteTexture(depL);
      gl.deleteTexture(depR);
    }

    // --- 2. Video empty (0x0 / readyState=0) -> first frame (320x180 green) -> resize (640x360 magenta) ---
    renderer.resize(512, 320, 1);
    const vid = document.createElement("video");
    vid.muted = true;
    vid.playsInline = true;
    // Stage 2a: completely empty video (0x0, readyState=0)
    renderer.renderView(makeFrame(cinemaView, vid), cinemaView.pose, cinemaView.fov, true);
    const emptyErr = gl.getError();
    const emptyStats = statsForEye(renderer.readPixels(), 512, 320);

    // Stage 2b: real 320x180 bright green MediaStream into the SAME <video> element
    const makeStreamCanvas = (w, h, color) => {
      const c = document.createElement("canvas");
      c.width = w; c.height = h;
      const ctx = c.getContext("2d");
      ctx.fillStyle = color;
      ctx.fillRect(0, 0, w, h);
      return { c, ctx };
    };
    const pumpVideo = async (videoEl, streamCanvas, color, wantW, wantH) => {
      const stream = streamCanvas.c.captureStream(30);
      videoEl.srcObject = stream;
      await videoEl.play();
      const deadline = performance.now() + 2000;
      while (performance.now() < deadline) {
        streamCanvas.ctx.fillStyle = color;
        streamCanvas.ctx.fillRect(0, 0, wantW, wantH);
        if (videoEl.readyState >= 2 && videoEl.videoWidth === wantW && videoEl.videoHeight === wantH) {
          await new Promise((r) => setTimeout(r, 60));
          break;
        }
        await new Promise((r) => setTimeout(r, 20));
      }
      return stream;
    };

    const sc1 = makeStreamCanvas(320, 180, "rgb(20, 235, 30)");
    const st1 = await pumpVideo(vid, sc1, "rgb(20, 235, 30)", 320, 180);
    renderer.renderView(makeFrame(cinemaView, vid), cinemaView.pose, cinemaView.fov, true);
    const firstErr = gl.getError();
    const firstStats = statsForEye(renderer.readPixels(), 512, 320);
    for (const tr of st1.getTracks()) tr.stop();

    // Stage 2c: resize to 640x360 bright magenta on the SAME <video> element
    const sc2 = makeStreamCanvas(640, 360, "rgb(235, 25, 220)");
    const st2 = await pumpVideo(vid, sc2, "rgb(235, 25, 220)", 640, 360);
    renderer.renderView(makeFrame(cinemaView, vid), cinemaView.pose, cinemaView.fov, true);
    const resizeErr = gl.getError();
    const resizeStats = statsForEye(renderer.readPixels(), 512, 320);
    for (const tr of st2.getTracks()) tr.stop();
    vid.srcObject = null;

    const videoCheck = {
      emptyRoomMean: emptyStats.roomMean,
      firstRgb: firstStats.screenRgb,
      resizeRgb: resizeStats.screenRgb,
      glError: emptyErr | firstErr | resizeErr,
      pass:
        emptyErr === 0 && firstErr === 0 && resizeErr === 0 &&
        emptyStats.roomMean > 8 &&
        firstStats.screenRgb[1] > 140 && firstStats.screenRgb[1] - firstStats.screenRgb[0] > 80 &&
        resizeStats.screenRgb[0] > 140 && resizeStats.screenRgb[2] > 140 &&
        resizeStats.screenRgb[0] - resizeStats.screenRgb[1] > 80,
    };

    // --- 3. Head-motion micro-shift shimmer check (5 x 2 mm steps in Living & Cinema) ---
    renderer.resize(512, 320, 1);
    const checkShimmer = (v) => {
      const pic = getFilm(1);
      const imgs = [];
      // The light of the film before it is gone by the first of them: that is
      // new only every 32 ms.
      renderer.renderView(makeFrame(v, pic), v.pose, v.fov, true);
      for (const dx of [-0.004, -0.002, 0, 0.002, 0.004]) {
        const p = shiftPose(v.pose, dx);
        renderer.renderView(makeFrame(v, pic), p, v.fov, false);
        imgs.push(renderer.readPixels());
      }
      const stepMaes = [];
      for (let i = 1; i < imgs.length; i++) {
        stepMaes.push(meanAbsDiff(imgs[i - 1], imgs[i]));
      }
      const maxStep = Math.max(...stepMaes);
      return { stepMaes, maxStep, pass: maxStep > 0.02 && maxStep < 2.5 };
    };
    const shimmerCheck = {
      cinema: checkShimmer(cinemaView),
      living: checkShimmer(livingView),
    };

    return { xrBaseLayerCheck, xrProjLayerCheck, videoCheck, shimmerCheck };
  },
};
} catch (err) {
  window.__bootError = String(err && err.stack ? err.stack : err);
}
</script></body></html>`;

  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    async fetch(req) {
      const url = new URL(req.url);
      if (url.pathname === "/") {
        return new Response(html, { headers: { "content-type": "text/html" } });
      }
      if (url.pathname === "/renderer.js") {
        return new Response(rendererJs, {
          headers: { "content-type": "application/javascript" },
        });
      }
      if (url.pathname.startsWith("/upload/") && req.method === "POST") {
        const name = decodeURIComponent(url.pathname.slice("/upload/".length));
        captured.set(name, new Uint8Array(await req.arrayBuffer()));
        return new Response("ok");
      }
      return rendererFile(url.pathname) ?? new Response("not found", { status: 404 });
    },
  });

  interface RuntimeChecksResult {
    xrBaseLayerCheck: {
      left: { screenMean: number; roomMean: number };
      right: { screenMean: number; roomMean: number };
      drained: number;
      parallax: number;
      glError: number;
      pass: boolean;
    };
    xrProjLayerCheck: {
      left: { screenMean: number; roomMean: number };
      right: { screenMean: number; roomMean: number };
      parallax: number;
      glError: number;
      pass: boolean;
    };
    videoCheck: {
      emptyRoomMean: number;
      firstRgb: number[];
      resizeRgb: number[];
      glError: number;
      pass: boolean;
    };
    shimmerCheck: {
      cinema: { stepMaes: number[]; maxStep: number; pass: boolean };
      living: { stepMaes: number[]; maxStep: number; pass: boolean };
    };
  }

  let runtimeChecks: RuntimeChecksResult;
  const chrome = await launchHeadlessChrome();
  try {
    await chrome.navigate(`http://127.0.0.1:${server.port}/`);
    const bootErr = await chrome.evalJson<string | null>("window.__bootError ?? null");
    if (bootErr) throw new Error(`Parity page boot failed:\n${bootErr}`);
    const unmasked = await chrome.evalJson<string | null>("window.__parity.unmasked");
    assertGpu(unmasked);
    console.log(`Browser GPU: ${unmasked}`);

    await chrome.evalJson("window.__parity.prepareAll()");
    const t0 = performance.now();
    await chrome.evalJson(`window.__parity.renderAll(${JSON.stringify(views)})`);
    console.log(
      `Rendered ${views.length} browser views in ${((performance.now() - t0) / 1000).toFixed(1)}s.`,
    );
    const cinemaView = views.find((v) => v.name === "cinema-home-bright")!;
    const livingView = views.find((v) => v.name === "living-home-feet")!;
    runtimeChecks = await chrome.evalJson<RuntimeChecksResult>(
      `window.__parity.verifyRuntimeChecks(${JSON.stringify(cinemaView)}, ${JSON.stringify(livingView)})`,
    );
  } finally {
    await chrome.close();
    server.stop(true);
  }

  interface ResultRow {
    name: string;
    mae: number;
    ssim: number;
    patch: { mean: number; x: number; y: number };
    maxDiff: number;
    pass: boolean;
    width: number;
    height: number;
    sideBySidePath?: string;
  }

  const results: ResultRow[] = [];
  const contactItems: Array<{ name: string; width: number; height: number; rgba: Uint8Array }> = [];

  for (const v of views) {
    const ref = new Uint8Array(readFileSync(join(refDir, `${v.name}.rgba`)));
    const web = captured.get(v.name);
    if (!web) throw new Error(`Missing browser capture for ${v.name}`);
    const m = compareImages(v.size[0], v.size[1], ref, web);
    const patch = worstPatch(v.size[0], v.size[1], ref, web);
    const pass = m.mae <= MAX_MAE && m.ssim >= MIN_SSIM && patch.mean <= MAX_PATCH;
    let sideBySidePath: string | undefined;

    if (v.saveSideBySide || !pass) {
      const sbs = sideBySideRgba(v.size[0], v.size[1], ref, web);
      sideBySidePath = join(PARITY_DIR, `${v.name}.png`);
      writeFileSync(sideBySidePath, encodePng(sbs.width, sbs.height, sbs.rgba));
      if (v.saveSideBySide) {
        contactItems.push({ name: v.name, width: sbs.width, height: sbs.height, rgba: sbs.rgba });
      }
    }

    results.push({
      name: v.name,
      mae: m.mae,
      ssim: m.ssim,
      patch,
      maxDiff: m.maxDiff,
      pass,
      width: v.size[0],
      height: v.size[1],
      sideBySidePath,
    });
  }

  // Verify stereo parallax differs identically between left & right eye.
  const stereoPairs: Array<[string, string]> = [
    ["cinema-home-bright", "cinema-home-right-eye"],
    ["deck-home-left-eye", "deck-home-right-eye"],
  ];
  let stereoOk = true;
  for (const [lName, rName] of stereoPairs) {
    const refL = new Uint8Array(readFileSync(join(refDir, `${lName}.rgba`)));
    const refR = new Uint8Array(readFileSync(join(refDir, `${rName}.rgba`)));
    const webL = captured.get(lName)!;
    const webR = captured.get(rName)!;
    const refShift = compareImages(1024, 640, refL, refR).mae;
    const webShift = compareImages(1024, 640, webL, webR).mae;
    const ok = refShift > 0.5 && Math.abs(refShift - webShift) < 0.8;
    if (!ok) stereoOk = false;
    console.log(
      `Stereo parallax ${lName} vs ${rName}: veron ΔMAE=${refShift.toFixed(2)}, web ΔMAE=${webShift.toFixed(2)} ${ok ? "OK" : "FAIL"}`,
    );
  }

  // Build contact sheet PNG of representative side-by-side pairs.
  if (contactItems.length > 0) {
    const cols = 4;
    const cellW = 512;
    const cellH = 160;
    const pad = 4;
    const rows = Math.ceil(contactItems.length / cols);
    const sheetW = cols * (cellW + pad) + pad;
    const sheetH = rows * (cellH + pad) + pad;
    const sheet = new Uint8Array(sheetW * sheetH * 4);
    for (let i = 0; i < sheet.length; i += 4) {
      sheet[i] = 18; sheet[i + 1] = 18; sheet[i + 2] = 22; sheet[i + 3] = 255;
    }
    for (let i = 0; i < contactItems.length; i++) {
      const item = contactItems[i]!;
      const col = i % cols;
      const row = Math.floor(i / cols);
      blitScaled(
        item.rgba,
        item.width,
        item.height,
        sheet,
        sheetW,
        pad + col * (cellW + pad),
        pad + row * (cellH + pad),
        cellW,
        cellH,
      );
    }
    const contactPath = join(PARITY_DIR, "contact-sheet.png");
    writeFileSync(contactPath, encodePng(sheetW, sheetH, sheet));
    console.log(`Contact sheet: ${contactPath}`);
  }

  // Sort worst first for clear summary.
  const byWorst = [...results].sort((a, b) => a.ssim - b.ssim || b.mae - a.mae);
  const failed = results.filter((r) => !r.pass);
  const worstMae = [...results].sort((a, b) => b.mae - a.mae)[0]!;
  const worstSsim = byWorst[0]!;

  console.log(`\nParity summary (${results.length} views):`);
  console.log(`  Passed: ${results.length - failed.length}/${results.length}`);
  console.log(
    `  Worst MAE : ${worstMae.name} = ${worstMae.mae.toFixed(3)}/255 (SSIM ${worstMae.ssim.toFixed(4)}, max ${worstMae.maxDiff})`,
  );
  console.log(
    `  Worst SSIM: ${worstSsim.name} = ${worstSsim.ssim.toFixed(4)} (MAE ${worstSsim.mae.toFixed(3)}/255, max ${worstSsim.maxDiff})`,
  );
  console.log("\nWorst patches of 16 x 16 pixels:");
  for (const r of [...results].sort((a, b) => b.patch.mean - a.patch.mean).slice(0, 12)) {
    console.log(
      `  ${r.patch.mean <= MAX_PATCH ? "PASS" : "FAIL"}  ${r.name.padEnd(28)} ${r.patch.mean.toFixed(1)}/255 at ${r.patch.x},${r.patch.y}`,
    );
  }
  console.log("\nWorst 12 views:");
  for (const r of byWorst.slice(0, 12)) {
    console.log(
      `  ${r.pass ? "PASS" : "FAIL"}  ${r.name.padEnd(28)} MAE=${r.mae.toFixed(3)}/255  SSIM=${r.ssim.toFixed(4)}  max=${r.maxDiff}`,
    );
  }

  const xrBase = runtimeChecks.xrBaseLayerCheck;
  const xrProj = runtimeChecks.xrProjLayerCheck;
  const vid = runtimeChecks.videoCheck;
  const shim = runtimeChecks.shimmerCheck;
  const runtimeOk =
    xrBase.pass && xrProj.pass && vid.pass && shim.cinema.pass && shim.living.pass;

  console.log(
    `WebXR XRWebGLLayer both-eyes check: L(film=${xrBase.left.screenMean.toFixed(1)}, room=${xrBase.left.roomMean.toFixed(1)}), R(film=${xrBase.right.screenMean.toFixed(1)}, room=${xrBase.right.roomMean.toFixed(1)}), ΔMAE=${xrBase.parallax.toFixed(2)}, drained=${xrBase.drained.toFixed(2)}, err=${xrBase.glError} ${xrBase.pass ? "OK" : "FAIL"}`,
  );
  console.log(
    `WebXR XRProjectionLayer both-eyes check: L(film=${xrProj.left.screenMean.toFixed(1)}, room=${xrProj.left.roomMean.toFixed(1)}), R(film=${xrProj.right.screenMean.toFixed(1)}, room=${xrProj.right.roomMean.toFixed(1)}), ΔMAE=${xrProj.parallax.toFixed(2)}, err=${xrProj.glError} ${xrProj.pass ? "OK" : "FAIL"}`,
  );
  console.log(
    `Video 0x0->320x180->640x360 check: emptyRoom=${vid.emptyRoomMean.toFixed(1)}, greenRGB=[${vid.firstRgb.map((n) => n.toFixed(0)).join(",")}], magentaRGB=[${vid.resizeRgb.map((n) => n.toFixed(0)).join(",")}], err=${vid.glError} ${vid.pass ? "OK" : "FAIL"}`,
  );
  console.log(
    `Head-motion 2mm shimmer check: Cinema maxStep=${shim.cinema.maxStep.toFixed(2)}, Living maxStep=${shim.living.maxStep.toFixed(2)} ${shim.cinema.pass && shim.living.pass ? "OK" : "FAIL"}`,
  );

  writeFileSync(
    join(PARITY_DIR, "report.json"),
    JSON.stringify(
      { total: results.length, failed: failed.length, stereoOk, runtimeChecks, results },
      null,
      2,
    ),
  );

  return failed.length === 0 && stereoOk && runtimeOk;
}
