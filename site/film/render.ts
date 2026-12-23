#!/usr/bin/env bun
//! Films the rooms for the website, with the renderer browsers have, into
//! ../video. Needs FFmpeg, Google Chrome, `bun install` in ../../web, and a folder
//! with what is on the screens, spring.mp4 and supertuxkart.mp4:
//! https://video.blender.org/w/3d95fb3d-c866-42c8-9db1-fe82f48ccb95 (CC BY 4.0) and
//! https://commons.wikimedia.org/wiki/File:SuperTuxKart_2.x_GP_with_24%25_handicap_and_road_tracks_(open_source_Mario_Kart-like_Linux_game).webm
//! (CC BY 3.0), of which its first minute is enough. The website's footer credits both.
//!
//!     ./render.ts films                  everything
//!     ./render.ts films marquee          one shot, which it keeps in VERON_FILM_DIR
//!     VERON_CUT=1 ./render.ts films friends   a film again from shots it has kept
//!     ./render.ts films marquee 0 4 8    pictures of a shot at these seconds
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createServer } from "../../web/node_modules/vite/dist/node/index.js";
import { FILMS, SHOTS, type Shot, SOURCES } from "./shots.ts";
import { browse } from "../../web/scripts/parity/ui/browser.ts";

const [films, only, ...times] = process.argv.slice(2);
if (!films) throw new Error("where are the films?");
const HERE = import.meta.dir;
const FPS = 60;
/** Drawn larger than it is shown, which with the renderer's own smoothing leaves
 *  no edge to shimmer. */
const DRAWN = [2560, 1440];
const SHOWN = [1920, 1080];
const OUT = process.env.VERON_FILM_DIR ?? mkdtempSync(join(tmpdir(), "veron-film-"));
mkdirSync(OUT, { recursive: true });

const run = async (...command: string[]) => {
  const { exitCode, stderr } = await Bun.$`${command}`.quiet().nothrow();
  if (exitCode) throw new Error(`${command.join(" ")}\n${stderr}`);
};
const site = await createServer({
  root: HERE,
  configFile: false,
  logLevel: "error",
  cacheDir: join(OUT, "vite"),
  server: { port: 0, host: "127.0.0.1", hmr: false, fs: { allow: [resolve(HERE, "../..")] } },
});
await site.listen();
const page = `http://127.0.0.1:${(site.httpServer!.address() as { port: number }).port}/`;
/** Where pictures go to, one after the other. */
let sink: (picture: Uint8Array) => Promise<void>;
const cors = { "access-control-allow-origin": "*" };
const desk = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  maxRequestBodySize: 1 << 28,
  async fetch(request) {
    if (request.method === "POST") {
      await sink(new Uint8Array(await request.arrayBuffer()));
      return new Response("", { headers: cors });
    }
    return new Response(Bun.file(join(OUT, new URL(request.url).pathname)), { headers: cors });
  },
});
const at = `http://127.0.0.1:${desk.port}`;
const browser = await browse(page, [
  "--use-gl=angle",
  "--use-angle=vulkan",
  "--enable-features=Vulkan",
  "--ignore-gpu-blocklist",
  "--disable-gpu-vsync",
]);
const RAW = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", DRAWN.join("x")];
const SMALLER = `scale=${SHOWN.join(":")}:flags=area`;

async function shoot(name: string, stills?: number[]): Promise<void> {
  const { seconds, film, on = "spring" } = await browser.run<Pick<Shot, "seconds" | "film" | "on">>(`studio.open("${name}")`);
  const pictures = join(OUT, `${name}-screen`);
  const rate = SOURCES[on];
  mkdirSync(pictures, { recursive: true });
  // It is wider than the screens are, and fills them.
  await run("ffmpeg", "-v", "error", "-y", "-ss", `${film}`, "-t", `${seconds + 0.5}`, "-i", join(films!, `${on}.mp4`),
    "-vf", `fps=${rate},crop=ih*16/9:ih,scale=1280:720`, "-q:v", "2", `${pictures}/%04d.jpg`);
  const take = (t: number) => {
    const picture = `${at}/${name}-screen/${`${Math.floor(t * rate + 1e-6) + 1}`.padStart(4, "0")}.jpg`;
    return browser.run(`studio.take(${t}, "${picture}", ${JSON.stringify(DRAWN)}, "${at}/")`);
  };
  if (stills) {
    for (const t of stills) {
      sink = async (picture) => {
        const to = Bun.spawn(["ffmpeg", "-v", "error", "-y", ...RAW, "-i", "-", "-vf", SMALLER, join(OUT, `${name}-${t}.png`)], { stdin: "pipe" });
        to.stdin.write(picture);
        await to.stdin.end();
        await to.exited;
      };
      await take(t);
    }
    return;
  }
  const to = Bun.spawn(["ffmpeg", "-v", "error", "-y", ...RAW, "-r", `${FPS}`, "-i", "-", "-vf",
    `${SMALLER},format=yuv444p`, "-c:v", "libx264", "-preset", "veryfast", "-crf", "8", join(OUT, `${name}.mkv`)], { stdin: "pipe" });
  sink = async (picture) => {
    to.stdin.write(picture);
    await to.stdin.flush();
  };
  const began = performance.now();
  for (let i = 0; i < seconds * FPS; i++) await take(i / FPS);
  await to.stdin.end();
  if (await to.exited) throw new Error(`${name} was not written`);
  console.log(`${name}: ${((performance.now() - began) / 1000).toFixed(0)} s`);
}
/** Joins the shots, each fading into the next, and writes what browsers take: AV1
 *  for screens, and something smaller for phones and whatever cannot play that. */
const FADE = 0.7;
const LOOPS = ["friends", "play"];
async function cut(name: string, shots: string[]): Promise<void> {
  const inputs = shots.flatMap((s) => ["-i", join(OUT, `${s}.mkv`)]);
  let [filter, last, at] = ["", "0:v", 0];
  for (const [i, shot] of shots.slice(0, -1).entries()) {
    at += SHOTS[shot]!.seconds - FADE;
    filter += `[${last}][${i + 1}:v]xfade=duration=${FADE}:offset=${at}[x${i}];`;
    last = `x${i}`;
  }
  // One that plays on its own fades into its own beginning.
  if (LOOPS.includes(name)) {
    const ends = at + SHOTS[shots.at(-1)!]!.seconds - FADE;
    filter += `[${last}]split[a][b];[a]trim=${FADE},setpts=PTS-STARTPTS[c];[b]trim=0:${FADE}[d];` +
      `[c][d]xfade=duration=${FADE}:offset=${ends - FADE}[loop];`;
    last = "loop";
  }
  const to = (file: string) => join(HERE, "../video", file);
  await Bun.$`mkdir -p ${to("")}`;
  const colors = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-movflags", "+faststart", "-an"];
  const yuv = "scale=out_color_matrix=bt709:out_range=tv";
  await Promise.all([
    run("ffmpeg", "-v", "error", "-y", ...inputs, "-filter_complex", `${filter}[${last}]${yuv},format=yuv420p10le`,
      "-c:v", "libsvtav1", "-preset", "4", "-crf", "38", ...colors, to(`${name}.av1.mp4`)),
    run("ffmpeg", "-v", "error", "-y", ...inputs, "-filter_complex", `${filter}[${last}]fps=30,${yuv}:w=1280:h=720,format=yuv420p`,
      "-c:v", "libx264", "-preset", "veryslow", "-crf", "26", ...colors, to(`${name}.mp4`)),
    run("ffmpeg", "-v", "error", "-y", "-ss", LOOPS.includes(name) ? `${FADE}` : "0", "-i", join(OUT, `${shots[0]}.mkv`), "-frames:v", "1", "-vf", "scale=1600:-2", "-q:v", "4", to(`${name}.jpg`)),
  ]);
}
try {
  for (let i = 0; !(await browser.run("!!window.studio")); i++) {
    if (i > 150) throw new Error("the page does not load");
    await Bun.sleep(100);
  }
  console.log(await browser.run("studio.gpu"), OUT);
  if (only && FILMS[only] && !times.length && process.env.VERON_CUT) await cut(only, FILMS[only]);
  else if (only) await shoot(only, times.length ? times.map(Number) : undefined);
  else {
    for (const [name, shots] of Object.entries(FILMS)) {
      for (const shot of shots) await shoot(shot);
      await cut(name, shots);
    }
  }
} finally {
  await browser.close();
  desk.stop(true);
  await site.close();
  if (!process.env.VERON_FILM_DIR) rmSync(OUT, { recursive: true });
}
