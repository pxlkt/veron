//! Compares the browser renderer with veron's own Vulkan renders across every
//! room, every seat, times of day, lighting states, shifts, gaze angles,
//! ambient environments, glass blur and lasers.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import type { Environment, Matrix, World } from "../../src/contract.ts";
import worldsJson from "../../generated/worlds.json";
import {
  SCRATCH_DIR,
  assertRadeon610M,
  blitScaled,
  compareImages,
  encodePng,
  launchHeadlessChrome,
  sideBySideRgba,
} from "../bench-chrome.ts";

const WEB = resolve(dirname(import.meta.path), "../..");
const ROOT = resolve(WEB, "..");
const GENERATED = join(WEB, "generated");
const PARITY_DIR = join(WEB, "parity", "rooms");

const MAX_MAE = 2.0;
const MIN_SSIM = 0.985;

interface WorldJson {
  name: string;
  inPenthouse: boolean;
  level: boolean;
  plan: {
    seats: Array<{ row: string; number: number; eye: [number, number, number] }>;
    home: number;
  };
  screen: {
    center: [number, number, number];
    half: [number, number];
    angles: [number, number, number];
  };
}

const WORLDS = worldsJson as unknown as Record<World, WorldJson>;

interface ParityViewSpec {
  name: string;
  size: [number, number];
  pose: Matrix;
  fov: [number, number, number, number];
  room: {
    world: World;
    time: number;
    amount: number;
    frame: Matrix;
    blink: number;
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
  glass: {
    pose: Matrix;
    size: [number, number];
    alpha: number;
    highlight: { rect: [number, number, number, number]; radius: number; amount: number } | null;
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

function screenPose(world: World): Matrix {
  const s = WORLDS[world].screen;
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

function roomScreenSpec(world: World, alpha = 1) {
  const s = WORLDS[world].screen;
  return {
    pose: screenPose(world),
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
      yawOffset?: number;
      pitch?: number;
      shift?: [number, number, number];
      eyeOffset?: number;
      time?: number;
      shade?: number;
      glow?: number;
      filmDivisor?: number;
      blink?: number;
      amount?: number;
      env?: Environment;
      fov?: [number, number, number, number];
      size?: [number, number];
      glass?: boolean;
      saveSideBySide?: boolean;
    } = {},
  ) => {
    const info = WORLDS[world];
    const seatIdx = opts.seat ?? info.plan.home;
    const seatEye = info.plan.seats[seatIdx]!.eye;
    const baseYaw = info.screen.angles[0];
    const basePitch = world === "Bedroom" ? info.screen.angles[1] * 0.65 : -0.045;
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
    const scr = filmDivisor > 0 ? roomScreenSpec(world, 1 - blink) : null;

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
        time: opts.time ?? (info.inPenthouse ? 1 : 0),
        amount,
        frame: LEVEL,
        blink,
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

  // --- 2. Penthouse Deck ---
  for (let i = 0; i < WORLDS.Deck.plan.seats.length; i++) {
    addRoom(`deck-seat${i + 1}-day`, "Deck", { seat: i, time: 0 });
    addRoom(`deck-seat${i + 1}-sunset`, "Deck", { seat: i, time: 1 });
    addRoom(`deck-seat${i + 1}-night`, "Deck", { seat: i, time: 2 });
  }
  addRoom("deck-home-mid-day-sunset", "Deck", { time: 0.45 });
  addRoom("deck-home-mid-sunset-night", "Deck", { time: 1.55 });
  addRoom("deck-home-night-dark", "Deck", { time: 2, filmDivisor: 18 });
  addRoom("deck-home-night-lights-on", "Deck", { time: 2, shade: 0.78 });
  addRoom("deck-home-night-glow-off", "Deck", { time: 2, glow: 0 });
  addRoom("deck-home-night-left", "Deck", { time: 2, eyeOffset: -0.032 });
  addRoom("deck-home-night-right", "Deck", { time: 2, eyeOffset: 0.032 });
  addRoom("deck-home-shift20cm", "Deck", { time: 1, shift: [0.18, 0.06, -0.06] });
  addRoom("deck-home-feet", "Deck", { time: 1, pitch: -1.1 });
  addRoom("deck-home-behind", "Deck", { time: 2, yawOffset: Math.PI, pitch: -0.06 });
  addRoom("deck-city-night", "Deck", {
    time: 2,
    yawOffset: -0.58,
    pitch: -0.05,
    fov: [-0.72, 0.72, 0.45, -0.45],
  });
  addRoom("deck-glass-panel", "Deck", { time: 1, glass: true });

  // --- 3. Living Room ---
  for (let i = 0; i < WORLDS.Living.plan.seats.length; i++) {
    addRoom(`living-seat${i + 1}-day`, "Living", { seat: i, time: 0 });
    addRoom(`living-seat${i + 1}-sunset`, "Living", { seat: i, time: 1 });
    addRoom(`living-seat${i + 1}-night`, "Living", { seat: i, time: 2 });
  }
  addRoom("living-home-mid", "Living", { time: 0.6 });
  addRoom("living-home-night-dark", "Living", { time: 2, filmDivisor: 18 });
  addRoom("living-home-night-lights-on", "Living", { time: 2, shade: 0.78 });
  addRoom("living-home-night-glow-off", "Living", { time: 2, glow: 0 });
  addRoom("living-home-shift20cm", "Living", { time: 2, shift: [0.14, 0.1, 0.1] });
  addRoom("living-home-feet", "Living", { time: 1, pitch: -1.0 });
  addRoom("living-home-behind", "Living", { time: 2, yawOffset: Math.PI, pitch: -0.05 });
  addRoom("living-home-right-eye", "Living", { time: 2, eyeOffset: 0.032 });

  // --- 4. Bedroom ---
  for (let i = 0; i < WORLDS.Bedroom.plan.seats.length; i++) {
    addRoom(`bedroom-seat${i + 1}-day`, "Bedroom", { seat: i, time: 0 });
    addRoom(`bedroom-seat${i + 1}-sunset`, "Bedroom", { seat: i, time: 1 });
    addRoom(`bedroom-seat${i + 1}-night`, "Bedroom", { seat: i, time: 2 });
  }
  addRoom("bedroom-home-mid", "Bedroom", { time: 1.4 });
  addRoom("bedroom-home-night-dark", "Bedroom", { time: 2, filmDivisor: 18 });
  addRoom("bedroom-home-night-lights-on", "Bedroom", { time: 2, shade: 0.78 });
  addRoom("bedroom-home-night-glow-off", "Bedroom", { time: 2, glow: 0 });
  addRoom("bedroom-home-shift20cm", "Bedroom", { time: 1, shift: [0.16, 0.08, -0.09] });
  addRoom("bedroom-home-feet", "Bedroom", { time: 1, pitch: -0.58 });
  addRoom("bedroom-home-behind", "Bedroom", { time: 1, yawOffset: Math.PI, pitch: -0.1 });
  addRoom("bedroom-home-right-eye", "Bedroom", { time: 2, eyeOffset: 0.032 });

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

/** Ensures Vulkan reference renders exist in scratchpad for `views`. */
async function ensureVulkanRefs(views: ParityViewSpec[]): Promise<string> {
  const specJson = JSON.stringify(views);
  const hash = createHash("sha256").update(specJson).digest("hex").slice(0, 16);
  const refDir = join(SCRATCH_DIR, `vk-refs-${hash}`);
  const specFile = join(refDir, "spec.json");
  const allPresent =
    existsSync(specFile) &&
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
  console.log(`Vulkan references ready in ${((performance.now() - t0) / 1000).toFixed(1)}s.`);
  return refDir;
}

async function bundleRenderer(): Promise<string> {
  const built = await Bun.build({
    entrypoints: [join(WEB, "src/render/index.ts")],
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
import { createRenderer } from "/renderer.js";
try {

const canvas = document.getElementById("c");
const renderer = createRenderer(canvas);
renderer.setStaticCanvasMode(true);
renderer.setMeshLoader(async (world) => {
  const res = await fetch("/mesh/" + world.toLowerCase() + ".bin");
  if (!res.ok) throw new Error("mesh fetch " + world + " " + res.status);
  return res.arrayBuffer();
});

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
    await Promise.all(["Cinema", "Deck", "Living", "Bedroom"].map((w) => renderer.prepare(w)));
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
      if (url.pathname.startsWith("/mesh/")) {
        const file = url.pathname.slice("/mesh/".length);
        return new Response(Bun.file(join(GENERATED, file)), {
          headers: { "content-type": "application/octet-stream" },
        });
      }
      if (url.pathname.startsWith("/upload/") && req.method === "POST") {
        const name = decodeURIComponent(url.pathname.slice("/upload/".length));
        captured.set(name, new Uint8Array(await req.arrayBuffer()));
        return new Response("ok");
      }
      return new Response("not found", { status: 404 });
    },
  });

  const chrome = await launchHeadlessChrome();
  try {
    await chrome.navigate(`http://127.0.0.1:${server.port}/`);
    const bootErr = await chrome.evalJson<string | null>("window.__bootError ?? null");
    if (bootErr) throw new Error(`Parity page boot failed:\n${bootErr}`);
    const unmasked = await chrome.evalJson<string | null>("window.__parity.unmasked");
    assertRadeon610M(unmasked);
    console.log(`Browser GPU: ${unmasked}`);

    await chrome.evalJson("window.__parity.prepareAll()");
    const t0 = performance.now();
    await chrome.evalJson(`window.__parity.renderAll(${JSON.stringify(views)})`);
    console.log(
      `Rendered ${views.length} browser views in ${((performance.now() - t0) / 1000).toFixed(1)}s.`,
    );
  } finally {
    await chrome.close();
    server.stop(true);
  }

  interface ResultRow {
    name: string;
    mae: number;
    ssim: number;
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
    const pass = m.mae <= MAX_MAE && m.ssim >= MIN_SSIM;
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
    ["deck-home-night-left", "deck-home-night-right"],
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
  console.log("\nWorst 12 views:");
  for (const r of byWorst.slice(0, 12)) {
    console.log(
      `  ${r.pass ? "PASS" : "FAIL"}  ${r.name.padEnd(28)} MAE=${r.mae.toFixed(3)}/255  SSIM=${r.ssim.toFixed(4)}  max=${r.maxDiff}`,
    );
  }

  writeFileSync(
    join(PARITY_DIR, "report.json"),
    JSON.stringify({ total: results.length, failed: failed.length, stereoOk, results }, null, 2),
  );

  return failed.length === 0 && stereoOk;
}
