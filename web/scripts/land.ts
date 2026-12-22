//! Draws the land round Stillwater into assets/land, once for every browser:
//! what takes veron's GPU half a second would keep a phone's busy for a
//! minute. Run it after a change to the shaders below, with `bun run land`.
//! It needs a GPU, cargo and avifenc, so its pictures are checked in.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "../..");
export const LAND_DIR = join(ROOT, "web/assets/land");
/** What land.comp keeps in r, g, b and a. */
export const CHANNELS = ["sunset", "high", "sky", "clear"] as const;

/** What the pictures were drawn from. */
export function landSources(): string {
  const hash = createHash("sha256");
  for (const file of ["src/land.comp", "src/valley.glsl"]) {
    hash.update(readFileSync(join(ROOT, file)));
  }
  return hash.digest("hex");
}

async function run(command: string[], env = {}): Promise<void> {
  const child = Bun.spawn(command, {
    cwd: ROOT,
    env: { ...process.env, ...env },
    stdout: "ignore",
    stderr: "inherit",
  });
  if ((await child.exited) !== 0) throw new Error(`${command[0]} failed`);
}

async function draw(): Promise<void> {
  const work = mkdtempSync(join(tmpdir(), "veron-land-"));
  const drawn = join(work, "land.pgm");
  await run(
    ["cargo", "test", "--bin", "veron", "environment::valley::tests::web_land", "--", "--ignored", "--exact"],
    { VERON_LAND_OUT: drawn },
  );
  const file = readFileSync(drawn);
  const header = file.subarray(0, 32).toString("latin1").match(/^P5\n(\d+) (\d+)\n255\n/);
  if (!header) throw new Error("the land is not a gray picture");
  const width = Number(header[1]);
  const height = Number(header[2]) / CHANNELS.length;
  mkdirSync(LAND_DIR, { recursive: true });
  for (const [i, channel] of CHANNELS.entries()) {
    const start = header[0].length + i * width * height;
    const gray = join(work, `${channel}.y4m`);
    const head = `YUV4MPEG2 W${width} H${height} F1:1 Ip A1:1 Cmono XCOLORRANGE=FULL\nFRAME\n`;
    writeFileSync(gray, Buffer.concat([Buffer.from(head), file.subarray(start, start + width * height)]));
    const out = join(LAND_DIR, `${channel}.avif`);
    await run(["avifenc", "--range", "full", "-s", "3", "-q", "62", "-j", "all", gray, out]);
  }
  writeFileSync(join(LAND_DIR, "sources.json"), `${JSON.stringify({ sha256: landSources() }, null, 2)}\n`);
}

if (import.meta.main) await draw();
