//! Benchmarks GPU time (EXT_disjoint_timer_query_webgl2 on Radeon 610M),
//! JS CPU time, per-frame allocations, cold load time, and compressed room
//! download sizes.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { brotliCompressSync, gzipSync } from "node:zlib";
import type { World } from "../src/contract.ts";
import { WORLDS } from "../src/render/worlds.ts";
import { plan } from "../src/ui/environment.ts";
import { plunge } from "../src/ui/splash.ts";
import {
  SCRATCH_DIR,
  assertGpu,
  launchHeadlessChrome,
  rendererFile,
  roomFiles,
} from "./bench-chrome.ts";

const WEB = resolve(dirname(import.meta.path), "..");

const EYE_W = 1680;
const EYE_H = 1760;
const MSAA = 4;
// The page's eye on a Chromebook.
const PAGE_W = 1920;
const PAGE_H = 1080;
/** GPU ms a frame may take: both eyes in a headset, and the page's on a small GPU. */
const TARGET_MS = 6;
const SMALL_TARGET_MS = 3;

async function ensureBenchVideo(): Promise<string> {
  mkdirSync(SCRATCH_DIR, { recursive: true });
  const path = join(SCRATCH_DIR, "bench-film-1080p.mp4");
  if (existsSync(path)) return path;
  // Generate a 3-second 1920x1080 30fps warm/cool animated video clip.
  const proc = Bun.spawn(
    [
      "ffmpeg",
      "-y",
      "-f",
      "lavfi",
      "-i",
      "testsrc2=size=1920x1080:rate=30:duration=3",
      "-c:v",
      "libx264",
      "-pix_fmt",
      "yuv420p",
      "-preset",
      "veryfast",
      "-crf",
      "28",
      "-movflags",
      "+faststart",
      path,
    ],
    { stdout: "ignore", stderr: "pipe" },
  );
  const code = await proc.exited;
  if (code !== 0) {
    // Fallback to VP8 WebM if libx264 is unavailable.
    const webm = join(SCRATCH_DIR, "bench-film-1080p.webm");
    const proc2 = Bun.spawn(
      [
        "ffmpeg",
        "-y",
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=1920x1080:rate=30:duration=3",
        "-c:v",
        "libvpx",
        "-b:v",
        "2M",
        webm,
      ],
      { stdout: "ignore", stderr: "inherit" },
    );
    const code2 = await proc2.exited;
    if (code2 !== 0) throw new Error("Failed to generate 1080p test video via ffmpeg");
    return webm;
  }
  return path;
}

interface ScenarioSpec {
  id: string;
  world: World;
  seat: number;
  time: number;
  easing: boolean;
  /** Whoever is in the pool stirs it. */
  splashes?: boolean;
  yawOffset?: number;
  pitchOffset?: number;
}

interface ScenarioResult {
  id: string;
  world: World;
  gpuMedianMs: number;
  gpuP95Ms: number;
  gpuMaxMs: number;
  smallMedianMs: number;
  cpuMedianMs: number;
  cpuP95Ms: number;
  disjointCount: number;
}

function buildScenarios(): ScenarioSpec[] {
  const list: ScenarioSpec[] = [];
  // Cinema: home, front-left corner, back-right corner, looking behind.
  list.push(
    { id: "Cinema-home", world: "Cinema", seat: WORLDS.Cinema.plan.home, time: 0, easing: false },
    { id: "Cinema-A1", world: "Cinema", seat: 0, time: 0, easing: false },
    { id: "Cinema-H12", world: "Cinema", seat: WORLDS.Cinema.plan.seats.length - 1, time: 0, easing: false },
    { id: "Cinema-behind", world: "Cinema", seat: WORLDS.Cinema.plan.home, time: 0, easing: false, yawOffset: Math.PI },
  );
  // The parts of the penthouse, the lake and the pool: seats, times of day, and between
  // those.
  for (const [name, world, first, home] of [
    ["Deck", "Penthouse", 0, 1],
    ["Living", "Penthouse", 3, 4],
    ["Bed", "Penthouse", 6, 7],
    ["Lake", "Lake", 0, WORLDS.Lake.plan.home],
    ["Pool", "WavePool", 1, WORLDS.WavePool.plan.home],
  ] as const) {
    list.push(
      { id: `${name}-s1-day`, world, seat: first, time: 0, easing: false },
      { id: `${name}-s2-day`, world, seat: home, time: 0, easing: false },
      { id: `${name}-s2-sunset`, world, seat: home, time: 1, easing: false },
      { id: `${name}-s2-night`, world, seat: home, time: 2, easing: false },
      { id: `${name}-s3-night`, world, seat: first + 2, time: 2, easing: false },
      { id: `${name}-s2-easing`, world, seat: home, time: 0, easing: true },
    );
  }
  // Someone has just jumped in, and all of that is another picture each frame.
  const pool = WORLDS.WavePool.plan.home;
  list.push({ id: "Pool-splash", world: "WavePool", seat: pool, time: 0, easing: false, splashes: true });
  // Its diner and its shop, and from each through all of the hall.
  const row = (name: string) => WORLDS.WavePool.plan.seats.findIndex((s) => s.row === name);
  for (const [name, seat] of [["Diner", row("C") + 4], ["Booth", row("D")], ["Shop", row("G")]] as const) {
    const at = { world: "WavePool", seat, easing: false } as const;
    list.push(
      { id: `${name}-day`, time: 0, ...at },
      { id: `${name}-night`, time: 2, ...at },
      { id: `${name}-behind`, time: 0, yawOffset: Math.PI, ...at },
    );
  }
  // From the deck through all of the inside.
  list.push({ id: "Deck-behind", world: "Penthouse", seat: 1, time: 2, easing: false, yawOffset: Math.PI });
  // The lake's seats: on the water ahead, and on the sky all round.
  const { seats, home } = WORLDS.Lake.plan;
  list.push(
    { id: "Lake-last-night", world: "Lake", seat: seats.length - 1, time: 2, easing: false },
    { id: "Lake-behind", world: "Lake", seat: home, time: 2, easing: false, yawOffset: Math.PI },
    { id: "Lake-up", world: "Lake", seat: home, time: 2, easing: false, pitchOffset: 0.9 },
  );
  // Those of one room alone: `bun run bench Lake`.
  const wanted = process.argv[2];
  return wanted ? list.filter((s) => s.world === wanted) : list;
}

async function bundleRendererMinified(): Promise<{ js: Buffer; gzip: Buffer; brotli: Buffer }> {
  const built = await Bun.build({
    entrypoints: [join(WEB, "src/render/index.ts")],
    target: "browser",
    format: "esm",
    minify: true,
  });
  if (!built.success) {
    throw new Error(`Bundle failed: ${built.logs.map((l) => l.message).join("\n")}`);
  }
  const js = Buffer.from(await built.outputs[0]!.arrayBuffer());
  return {
    js,
    gzip: gzipSync(js, { level: 9 }),
    brotli: brotliCompressSync(js),
  };
}

async function main(): Promise<void> {
  const videoPath = await ensureBenchVideo();
  const videoBytes = readFileSync(videoPath);
  const videoMime = videoPath.endsWith(".mp4") ? "video/mp4" : "video/webm";

  const bundle = await bundleRendererMinified();
  const jumped = plunge(plan("WavePool").ground, [0, -7], 0, 0.15);

  // Compute compressed download sizes per room (renderer JS + room mesh).
  const downloadSizes: Record<World, { jsGzip: number; roomGzip: number; totalGzip: number; totalBrotli: number }> = {
    Cinema: { jsGzip: 0, roomGzip: 0, totalGzip: 0, totalBrotli: 0 },
    Penthouse: { jsGzip: 0, roomGzip: 0, totalGzip: 0, totalBrotli: 0 },
    Lake: { jsGzip: 0, roomGzip: 0, totalGzip: 0, totalBrotli: 0 },
    WavePool: { jsGzip: 0, roomGzip: 0, totalGzip: 0, totalBrotli: 0 },
  };

  for (const world of ["Cinema", "Penthouse", "Lake", "WavePool"] as const) {
    let roomGzip = 0;
    let roomBrotli = 0;
    for (const file of roomFiles(world)) {
      const raw = readFileSync(file);
      // The rest is as small as it gets.
      const plain = file.endsWith(".bin");
      roomGzip += plain ? gzipSync(raw, { level: 9 }).byteLength : raw.byteLength;
      roomBrotli += plain ? brotliCompressSync(raw).byteLength : raw.byteLength;
    }
    downloadSizes[world] = {
      jsGzip: bundle.gzip.byteLength,
      roomGzip,
      totalGzip: bundle.gzip.byteLength + roomGzip,
      totalBrotli: bundle.brotli.byteLength + roomBrotli,
    };
  }

  const benchHtml = `<!doctype html><html><body style="margin:0;background:#000">
<canvas id="c" width="1280" height="720"></canvas>
<video id="v" src="/film" autoplay loop muted playsinline style="display:none"></video>
<script type="module">
import { createRenderer } from "/renderer.js";

const WORLDS = ${JSON.stringify(WORLDS)};
const EYE_W = ${EYE_W}, EYE_H = ${EYE_H}, MSAA = ${MSAA};
const PAGE_W = ${PAGE_W}, PAGE_H = ${PAGE_H};
const LEVEL = [[1,0,0,0],[0,1,0,0],[0,0,1,0]];
const FOV_L = [-1.39, 1.25, 1.47, -1.46];
const FOV_R = [-1.25, 1.39, 1.47, -1.46];
const FOV_PAGE = [-1.28, 1.28, 0.72, -0.72];

function poseAimed(o, yaw, rise) {
  const s = Math.sin(yaw), c = Math.cos(yaw), sr = Math.sin(rise), cr = Math.cos(rise);
  return [[c, -s*sr, -s*cr, o[0]], [0, cr, -sr, o[1]], [s, c*sr, c*cr, o[2]]];
}
function poseAbout(m, piv, ax, ang) {
  const sin = Math.sin(ang), cos = Math.cos(ang);
  const turn = (v) => {
    const along = (ax[0]*v[0]+ax[1]*v[1]+ax[2]*v[2])*(1-cos);
    const sx = ax[1]*v[2]-ax[2]*v[1], sy = ax[2]*v[0]-ax[0]*v[2], sz = ax[0]*v[1]-ax[1]*v[0];
    return [v[0]*cos+sx*sin+ax[0]*along, v[1]*cos+sy*sin+ax[1]*along, v[2]*cos+sz*sin+ax[2]*along];
  };
  const c0 = turn([m[0][0],m[1][0],m[2][0]]);
  const c1 = turn([m[0][1],m[1][1],m[2][1]]);
  const c2 = turn([m[0][2],m[1][2],m[2][2]]);
  const arm = turn([m[0][3]-piv[0],m[1][3]-piv[1],m[2][3]-piv[2]]);
  return [[c0[0],c1[0],c2[0],piv[0]+arm[0]],[c0[1],c1[1],c2[1],piv[1]+arm[1]],[c0[2],c1[2],c2[2],piv[2]+arm[2]]];
}
function screenPose(s) {
  const base = poseAimed(s.center, s.angles[0], s.angles[1]);
  return poseAbout(base, s.center, [base[0][2], base[1][2], base[2][2]], s.angles[2]);
}
function eyePose(at, yaw, pitch) {
  const t = poseAbout(LEVEL, [0,0,0], [0,1,0], -yaw);
  const m = poseAbout(t, [0,0,0], [t[0][0], t[1][0], t[2][0]], pitch);
  m[0][3] = at[0]; m[1][3] = at[1]; m[2][3] = at[2];
  return m;
}
function translateLocal(m, x, y, z) {
  return [
    [m[0][0], m[0][1], m[0][2], m[0][3] + m[0][0]*x + m[0][1]*y + m[0][2]*z],
    [m[1][0], m[1][1], m[1][2], m[1][3] + m[1][0]*x + m[1][1]*y + m[1][2]*z],
    [m[2][0], m[2][1], m[2][2], m[2][3] + m[2][0]*x + m[2][1]*y + m[2][2]*z],
  ];
}

// Realistic theater panel (692 x 264 mockup px = 0.5767 x 0.22 m).
function drawTheaterPanel(ctx) {
  const w = ctx.canvas.width, h = ctx.canvas.height;
  ctx.fillStyle = "rgba(18, 20, 28, 0.52)";
  ctx.beginPath();
  ctx.roundRect(0, 0, w * 0.36, h, 22);
  ctx.roundRect(w * 0.38, 0, w * 0.62, h, 22);
  ctx.fill();
  ctx.fillStyle = "rgba(255, 255, 255, 0.92)";
  ctx.font = "600 18px sans-serif";
  ctx.fillText("Rooms", 24, 34);
  ctx.fillText("Pick a seat", w * 0.42, 34);
  ctx.fillStyle = "rgba(255, 255, 255, 0.24)";
  for (let r = 0; r < 4; r++) {
    for (let c = 0; c < 8; c++) {
      ctx.fillRect(w * 0.44 + c * 28, 60 + r * 36, 20, 22);
    }
  }
}

const canvas = document.getElementById("c");
const video = document.getElementById("v");
const renderer = createRenderer(canvas);

const gl = renderer.gl;
const dbg = gl.getExtension("WEBGL_debug_renderer_info");
const unmasked = dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : null;
const tq = renderer.caps.timerQuery;

const splash = {
  revision: 0,
  pictureSize: () => ${JSON.stringify(jumped.pictureSize())},
  count: () => ${jumped.count()},
  picture: () => (splash.bytes ??= new Uint8Array(${JSON.stringify([...jumped.picture()])})),
};
async function waitVideoReady() {
  if (video.readyState < 2) {
    await new Promise((res) => {
      video.addEventListener("canplay", res, { once: true });
      video.play().catch(() => {});
    });
  }
  await video.play().catch(() => {});
  // Wait a moment so video frames are actively advancing.
  await new Promise((r) => setTimeout(r, 120));
}

function makeScenarioFrame(sc) {
  const info = WORLDS[sc.world];
  const { eye: seatEye, part } = info.plan.seats[sc.seat];
  const { screen: scr, level } = info.plan.parts[part];
  const yaw = scr.angles[0] + (sc.yawOffset || 0);
  const pitch = (level ? scr.angles[1] * 0.65 : -0.045) + (sc.pitchOffset || 0);
  const center = eyePose(seatEye, yaw, pitch);
  const left = { pose: translateLocal(center, -0.032, 0, 0), fov: FOV_L };
  const right = { pose: translateLocal(center, 0.032, 0, 0), fov: FOV_R };
  const panelPose = translateLocal(center, 0, -0.26, -1.0);
  const frame = {
    sky: {
      room: { world: sc.world, part, time: sc.time, amount: 1, frame: LEVEL, blink: 0, drained: 0, tide: 0 },
      environment: "Black",
      previous: "Black",
      fade: 1,
      shade: 0.36,
      glow: { center: [0.5, 0.5], extent: [0.22, 0.22], amount: 0.55 },
      seconds: 12,
      frame: LEVEL,
    },
    screen: {
      picture: video,
      place: { pose: screenPose(scr), size: [scr.half[0] * 2, scr.half[1] * 2], curve: 0 },
      alpha: 1,
    },
    surfaces: [
      {
        key: "theater-panel",
        place: { pose: panelPose, size: [692 / 1200, 264 / 1200], curve: 0 },
        alpha: 1,
        revision: "theater-v1",
        draw: drawTheaterPanel,
        order: 0,
        highlight: { rect: [0.42, 0.25, 0.16, 0.14], radius: 0.08, amount: 0.25 },
      },
    ],
    beams: [
      { ray: translateLocal(center, 0.2, -0.25, -0.25), length: 0.78 },
    ],
    splash: sc.splashes ? splash : null,
  };
  return { frame, center, left, right };
}

function percentile(arr, p) {
  const s = [...arr].sort((a, b) => a - b);
  return s[Math.min(s.length - 1, Math.floor(s.length * p))];
}

window.__drop = () => gl.getExtension("WEBGL_lose_context").loseContext();
window.__bench = {
  unmasked,
  hasTimerQuery: Boolean(tq),
  videoInfo() {
    return { w: video.videoWidth, h: video.videoHeight, paused: video.paused, t: video.currentTime };
  },
  async prepare(world) {
    await waitVideoReady();
    await renderer.prepare(world);
  },
  async runScenario(sc, small) {
    renderer.setSmallGpu(small);
    const { frame, center, left, right } = makeScenarioFrame(sc);
    if (small) renderer.resize(PAGE_W, PAGE_H, 1);
    const draw = small
      ? () => renderer.renderView(frame, center, FOV_PAGE)
      : () => renderer.renderStereo(frame, left, right, EYE_W, EYE_H, MSAA, false);
    const [warmup, iters] = small ? [40, 60] : [10, 30];
    if (!tq) throw new Error("EXT_disjoint_timer_query_webgl2 unavailable");

    // Warmup burst: brings AMDGPU DPM out of 400 MHz idle to active VR boost clock
    // (same sustained-load condition as veron's own Vulkan benchmark).
    for (let i = 0; i < warmup; i++) {
      if (sc.easing) frame.sky.room.time = (i / Math.max(1, warmup - 1)) * 2;
      splash.revision++;
      draw();
    }
    gl.flush();
    await new Promise((r) => setTimeout(r, 8));

    const queries = [];
    const cpuTimes = [];
    for (let i = 0; i < iters; i++) {
      if (sc.easing) frame.sky.room.time = (i / Math.max(1, iters - 1)) * 2;
      splash.revision++;
      // Yield briefly every 4 frames so Chrome's 30fps video decoder advances smoothly
      // while GPU stays continuously busy at boost clock.
      if (i > 0 && (i & 3) === 0) {
        gl.flush();
        await new Promise((r) => setTimeout(r, 1));
      }
      const q = gl.createQuery();
      gl.beginQuery(tq.TIME_ELAPSED_EXT, q);
      const t0 = performance.now();
      draw();
      const t1 = performance.now();
      gl.endQuery(tq.TIME_ELAPSED_EXT);
      queries.push(q);
      cpuTimes.push(t1 - t0);
    }
    gl.finish();

    // Poll until all query results are ready.
    const gpuTimes = [];
    let disjointCount = 0;
    for (const q of queries) {
      let spins = 0;
      while (!gl.getQueryParameter(q, gl.QUERY_RESULT_AVAILABLE) && spins++ < 1000) {
        await new Promise((r) => setTimeout(r, 1));
      }
      const disjoint = gl.getParameter(tq.GPU_DISJOINT_EXT);
      const ns = gl.getQueryParameter(q, gl.QUERY_RESULT);
      gl.deleteQuery(q);
      if (disjoint) {
        disjointCount++;
      } else {
        gpuTimes.push(ns / 1e6);
      }
    }
    return {
      id: sc.id,
      world: sc.world,
      gpuMedianMs: percentile(gpuTimes, 0.5),
      gpuP95Ms: percentile(gpuTimes, 0.95),
      gpuMaxMs: Math.max(...gpuTimes),
      cpuMedianMs: percentile(cpuTimes, 0.5),
      cpuP95Ms: percentile(cpuTimes, 0.95),
      disjointCount,
    };
  },
  runAllocLoop(iters = 200) {
    const { frame, left, right } = makeScenarioFrame({
      id: "alloc",
      world: "Penthouse",
      seat: 1,
      time: 1,
      easing: false,
    });
    const t0 = performance.now();
    for (let i = 0; i < iters; i++) {
      renderer.renderStereo(frame, left, right, EYE_W, EYE_H, MSAA, false);
    }
    const cpuTotalMs = performance.now() - t0;
    gl.finish();
    return { iters, cpuAvgMs: cpuTotalMs / iters };
  },
};
</script></body></html>`;

  const coldHtml = (world: World) => `<!doctype html><html><body style="margin:0;background:#000">
<canvas id="c" width="1280" height="720"></canvas>
<script type="module">
import { createRenderer } from "/renderer.js";
const WORLDS = ${JSON.stringify(WORLDS)};
const world = ${JSON.stringify(world)};
const LEVEL = [[1,0,0,0],[0,1,0,0],[0,0,1,0]];
const canvas = document.getElementById("c");
const renderer = createRenderer(canvas);
window.__coldDone = (async () => {
  await renderer.prepare(world);
  const { seats, home } = WORLDS[world].plan;
  const { eye: seatEye, part } = seats[home];
  const viewer = [[1,0,0,seatEye[0]],[0,1,0,seatEye[1]],[0,0,1,seatEye[2]]];
  renderer.render({
    sky: {
      room: { world, part, time: 1, amount: 1, frame: LEVEL, blink: 0, drained: 0, tide: 0 },
      environment: "Black",
      previous: "Black",
      fade: 1,
      shade: 0.36,
      glow: null,
      seconds: 0,
      frame: LEVEL,
    },
    screen: null,
    surfaces: [],
    beams: [],
  }, viewer);
  renderer.gl.finish();
  return performance.now();
})();
window.__drop = () => renderer.gl.getExtension("WEBGL_lose_context").loseContext();
</script></body></html>`;

  const server = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    fetch(req) {
      const url = new URL(req.url);
      if (url.pathname === "/") {
        return new Response(benchHtml, { headers: { "content-type": "text/html" } });
      }
      if (url.pathname === "/cold") {
        const w = (url.searchParams.get("world") ?? "Cinema") as World;
        return new Response(coldHtml(w), { headers: { "content-type": "text/html" } });
      }
      if (url.pathname === "/renderer.js") {
        return new Response(new Uint8Array(bundle.gzip), {
          headers: {
            "content-type": "application/javascript",
            "content-encoding": "gzip",
          },
        });
      }
      if (url.pathname === "/film") {
        return new Response(videoBytes, { headers: { "content-type": videoMime } });
      }
      return rendererFile(url.pathname) ?? new Response("not found", { status: 404 });
    },
  });

  const chrome = await launchHeadlessChrome();
  const scenarios = buildScenarios();
  const results: ScenarioResult[] = [];
  const coldTimes: Record<World, number> = { Cinema: 0, Penthouse: 0, Lake: 0, WavePool: 0 };
  let unmasked = "";
  let allocBytesPerFrame = 0;

  try {
    await chrome.call("Network.enable");
    await chrome.call("Network.setCacheDisabled", { cacheDisabled: true });
    // A page that is left keeps its rooms on the GPU for a while, whose own memory
    // does not hold them all: every other room would be slower for it.
    const visit = async (path: string) => {
      await chrome.evalJson("window.__drop?.()");
      await Bun.sleep(150);
      await chrome.navigate(`http://127.0.0.1:${server.port}${path}`);
    };

    // 1. Cold page load from localhost to first room on screen (with cache disabled).
    for (const world of ["Cinema", "Penthouse", "Lake", "WavePool"] as const) {
      await visit(`/cold?world=${world}`);
      const ms = await chrome.evalJson<number>("window.__coldDone");
      coldTimes[world] = ms;
    }

    // 2. Stereo 1680x1760x2 4x MSAA GPU + CPU benchmark with playing 1080p film & open theater panel,
    // and one 1080p eye of a page as on a small GPU.
    const open = async (world: World) => {
      await visit("/");
      await chrome.evalJson(`window.__bench.prepare("${world}")`);
    };
    await open(scenarios[0]!.world);
    unmasked = (await chrome.evalJson<string | null>("window.__bench.unmasked")) ?? "";
    assertGpu(unmasked);
    const hasTq = await chrome.evalJson<boolean>("window.__bench.hasTimerQuery");
    if (!hasTq) throw new Error("EXT_disjoint_timer_query_webgl2 missing");

    const vinfo = await chrome.evalJson<{ w: number; h: number; paused: boolean; t: number }>(
      "window.__bench.videoInfo()",
    );
    console.log(`GPU: ${unmasked}`);
    console.log(`Video: ${vinfo.w}x${vinfo.h} paused=${vinfo.paused} t=${vinfo.t.toFixed(2)}s`);
    console.log(`Stereo target: 2 x ${EYE_W}x${EYE_H} ${MSAA}x MSAA + theater panel + laser`);
    console.log(`Small GPU: ${PAGE_W}x${PAGE_H} of a page\n`);

    // One room at a time, as one is in them, and either the eyes or the page: what
    // comes last gets the slow memory if it does not all fit.
    for (const world of new Set(scenarios.map((s) => s.world))) {
      const those = scenarios.filter((s) => s.world === world);
      const run = async (small: boolean) => {
        await open(world);
        const all: ScenarioResult[] = [];
        for (const sc of those) {
          all.push(await chrome.evalJson(`window.__bench.runScenario(${JSON.stringify(sc)}, ${small})`));
        }
        return all;
      };
      const eyes = await run(false);
      const page = await run(true);
      eyes.forEach((r, i) => {
        r.smallMedianMs = page[i]!.gpuMedianMs;
        results.push(r);
        console.log(
          `  ${r.id.padEnd(20)} GPU median=${r.gpuMedianMs.toFixed(2)}ms  p95=${r.gpuP95Ms.toFixed(2)}ms  max=${r.gpuMaxMs.toFixed(2)}ms | small median=${r.smallMedianMs.toFixed(2)}ms | CPU median=${r.cpuMedianMs.toFixed(3)}ms`,
        );
      });
    }

    // 3. Steady-state per-frame heap allocation check via slope (500 vs 100 frames)
    // after full JIT warmup so one-time compilation & CDP overhead cancel out.
    await open("Penthouse");
    await chrome.call("HeapProfiler.enable");
    await chrome.call("Performance.enable");
    await chrome.evalJson("window.__bench.runAllocLoop(500)");
    await chrome.call("HeapProfiler.collectGarbage");
    const m0 = await chrome.call<{ metrics: Array<{ name: string; value: number }> }>(
      "Performance.getMetrics",
    );
    const h0 = m0.metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? 0;
    await chrome.evalJson("window.__bench.runAllocLoop(100)");
    const m1 = await chrome.call<{ metrics: Array<{ name: string; value: number }> }>(
      "Performance.getMetrics",
    );
    const h1 = m1.metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? 0;

    await chrome.call("HeapProfiler.collectGarbage");
    const m2 = await chrome.call<{ metrics: Array<{ name: string; value: number }> }>(
      "Performance.getMetrics",
    );
    const h2 = m2.metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? 0;
    const allocRun = await chrome.evalJson<{ iters: number; cpuAvgMs: number }>(
      "window.__bench.runAllocLoop(600)",
    );
    const m3 = await chrome.call<{ metrics: Array<{ name: string; value: number }> }>(
      "Performance.getMetrics",
    );
    const h3 = m3.metrics.find((m) => m.name === "JSHeapUsedSize")?.value ?? 0;

    const delta100 = h1 - h0;
    const delta600 = h3 - h2;
    allocBytesPerFrame = Math.max(0, (delta600 - delta100) / 500);
    console.log(
      `\nAllocation check (slope 600 vs 100 frames): Δ100=${delta100} B, Δ600=${delta600} B => ${allocBytesPerFrame.toFixed(1)} B/frame, tight CPU avg=${allocRun.cpuAvgMs.toFixed(3)}ms`,
    );
  } finally {
    await chrome.close();
    server.stop(true);
  }

  console.log("\nCold load to room on screen (cache disabled, localhost):");
  for (const w of ["Cinema", "Penthouse", "Lake", "WavePool"] as const) {
    console.log(`  ${w.padEnd(10)} ${coldTimes[w].toFixed(1)} ms  (target <= 300 ms)`);
  }

  console.log("\nCompressed download size per room (renderer JS + room asset):");
  for (const w of ["Cinema", "Penthouse", "Lake", "WavePool"] as const) {
    const d = downloadSizes[w];
    console.log(
      `  ${w.padEnd(10)} gzip=${(d.totalGzip / 1024).toFixed(1)} KB (js ${(d.jsGzip / 1024).toFixed(1)} + room ${(d.roomGzip / 1024).toFixed(1)}), brotli=${(d.totalBrotli / 1024).toFixed(1)} KB  (target <= 1536 KB)`,
    );
  }

  const worstGpu = [...results].sort((a, b) => b.gpuMedianMs - a.gpuMedianMs)[0]!;
  const worstSmall = [...results].sort((a, b) => b.smallMedianMs - a.smallMedianMs)[0]!;
  const worstCpu = [...results].sort((a, b) => b.cpuMedianMs - a.cpuMedianMs)[0]!;
  console.log("\nSummary:");
  console.log(`  Worst GPU median: ${worstGpu.id} = ${worstGpu.gpuMedianMs.toFixed(2)} ms (target <= ${TARGET_MS} ms)`);
  console.log(`  Worst small GPU median: ${worstSmall.id} = ${worstSmall.smallMedianMs.toFixed(2)} ms (target <= ${SMALL_TARGET_MS} ms)`);
  console.log(`  Worst CPU median: ${worstCpu.id} = ${worstCpu.cpuMedianMs.toFixed(3)} ms (target <= 0.300 ms)`);
  console.log(`  Allocations/frame: ${allocBytesPerFrame.toFixed(1)} B/frame (target 0 B)`);

  const report = {
    timestamp: new Date().toISOString(),
    gpu: unmasked,
    results,
    coldTimes,
    downloadSizes,
    allocBytesPerFrame,
  };
  writeFileSync(join(SCRATCH_DIR, "bench-latest.json"), JSON.stringify(report, null, 2));
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
