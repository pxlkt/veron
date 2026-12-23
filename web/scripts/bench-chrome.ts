//! Shared headless Chrome CDP harness targeting the integrated Radeon 610M
//! (`/dev/dri/renderD129`, PCI 0b:00.0), plus PNG encoding and SSIM/MAE metrics.
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { deflateSync } from "node:zlib";
import { readMesh } from "../src/render/hall.ts";
import { MATERIALS } from "../src/render/materials.ts";
import { lakeMade } from "../generated/shaders.ts";

/** What these scripts make for themselves, and may find again. */
export const SCRATCH_DIR = "/var/tmp/veron-web";

const CHROME_BIN = "/usr/bin/google-chrome-stable";

export interface ChromeSession {
  call<T = unknown>(method: string, params?: Record<string, unknown>): Promise<T>;
  evalJson<T = unknown>(expression: string, awaitPromise?: boolean): Promise<T>;
  navigate(url: string): Promise<void>;
  close(): Promise<void>;
}

/** What rooms have to run well on, or with VERON_BENCH_BIG=1 the card beside it. */
export const GPU = process.env.VERON_BENCH_BIG
  ? { name: "Radeon RX 7800 XT", names: ["NAVI 32", "NAVI32", "7800"], node: "renderD128", at: "pci-0000_03_00_0", id: "1002:747e" }
  : { name: "Radeon 610M", names: ["RAPHAEL", "0X0000164E", "610M"], node: "renderD129", at: "pci-0000_0b_00_0", id: "1002:164e" };

/**
 * Launches headless Chrome bound to the Radeon 610M (`/dev/dri/renderD129`)
 * with an isolated profile directory and tears it down strictly by PID.
 */
export async function launchHeadlessChrome(url = "about:blank"): Promise<ChromeSession> {
  mkdirSync(SCRATCH_DIR, { recursive: true });
  const profileDir = mkdtempSync(`${SCRATCH_DIR}/chrome-prof-`);
  const debugPort = 20000 + Math.floor(Math.random() * 25000);

  const proc = Bun.spawn(
    [
      CHROME_BIN,
      "--headless=new",
      `--user-data-dir=${profileDir}`,
      `--remote-debugging-port=${debugPort}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-background-networking",
      "--disable-gpu-vsync",
      "--use-gl=angle",
      "--use-angle=vulkan",
      "--enable-features=Vulkan",
      "--ignore-gpu-blocklist",
      `--render-node-override=/dev/dri/${GPU.node}`,
      "--autoplay-policy=no-user-gesture-required",
      "--window-size=1680,1760",
      url,
    ],
    {
      env: {
        ...process.env,
        DRI_PRIME: GPU.at,
        MESA_VK_DEVICE_SELECT: `${GPU.id}!`,
      },
      stdout: "ignore",
      stderr: "pipe",
    },
  );

  let ws: WebSocket | null = null;
  let closed = false;

  const cleanup = async () => {
    if (closed) return;
    closed = true;
    try {
      ws?.close();
    } catch {}
    try {
      proc.kill();
    } catch {}
    await proc.exited;
    rmSync(profileDir, { recursive: true, force: true });
  };

  try {
    let wsUrl = "";
    for (let attempt = 0; attempt < 80; attempt++) {
      try {
        const targets = (await fetch(`http://127.0.0.1:${debugPort}/json/list`).then((r) =>
          r.json(),
        )) as Array<{ type: string; webSocketDebuggerUrl?: string }>;
        const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
        if (page?.webSocketDebuggerUrl) {
          wsUrl = page.webSocketDebuggerUrl;
          break;
        }
      } catch {}
      await Bun.sleep(100);
    }
    if (!wsUrl) {
      throw new Error("Timed out connecting to headless Chrome CDP");
    }

    const socket = new WebSocket(wsUrl);
    ws = socket;
    await new Promise<void>((res, rej) => {
      socket.onopen = () => res();
      socket.onerror = (err) => rej(err);
    });

    let nextId = 1;
    const pending = new Map<
      number,
      { resolve: (v: unknown) => void; reject: (e: Error) => void }
    >();
    const eventListeners = new Map<string, Array<(params: unknown) => void>>();

    socket.onmessage = (ev) => {
      const msg = JSON.parse(String(ev.data)) as {
        id?: number;
        result?: unknown;
        error?: { message?: string };
        method?: string;
        params?: unknown;
      };
      if (msg.id !== undefined) {
        const entry = pending.get(msg.id);
        if (entry) {
          pending.delete(msg.id);
          if (msg.error) {
            entry.reject(new Error(`CDP error: ${JSON.stringify(msg.error)}`));
          } else {
            entry.resolve(msg.result);
          }
        }
      } else if (msg.method) {
        const listeners = eventListeners.get(msg.method);
        if (listeners) {
          for (const fn of listeners) fn(msg.params);
        }
      }
    };

    const call = <T = unknown>(
      method: string,
      params: Record<string, unknown> = {},
    ): Promise<T> => {
      const id = nextId++;
      return new Promise<T>((resolve, reject) => {
        pending.set(id, {
          resolve: resolve as (v: unknown) => void,
          reject,
        });
        socket.send(JSON.stringify({ id, method, params }));
      });
    };

    await call("Page.enable");
    await call("Runtime.enable");

    const onEvent = (method: string, fn: (params: unknown) => void) => {
      let arr = eventListeners.get(method);
      if (!arr) {
        arr = [];
        eventListeners.set(method, arr);
      }
      arr.push(fn);
      return () => {
        const list = eventListeners.get(method);
        if (!list) return;
        const idx = list.indexOf(fn);
        if (idx >= 0) list.splice(idx, 1);
      };
    };

    return {
      call,
      async evalJson<T = unknown>(expression: string, awaitPromise = true): Promise<T> {
        const res = await call<{
          result?: { value?: T; description?: string };
          exceptionDetails?: { text?: string; exception?: { description?: string } };
        }>("Runtime.evaluate", {
          expression,
          returnByValue: true,
          awaitPromise,
        });
        if (res.exceptionDetails) {
          const detail =
            res.exceptionDetails.exception?.description ??
            res.exceptionDetails.text ??
            "JS exception";
          throw new Error(`Browser exception: ${detail}`);
        }
        return res.result?.value as T;
      },
      async navigate(targetUrl: string): Promise<void> {
        const loaded = new Promise<void>((resolve) => {
          const off = onEvent("Page.loadEventFired", () => {
            off();
            resolve();
          });
        });
        await call("Page.navigate", { url: targetUrl });
        await loaded;
      },
      close: cleanup,
    };
  } catch (err) {
    await cleanup();
    throw err;
  }
}

export function assertGpu(unmaskedRenderer: string | null): void {
  if (!unmaskedRenderer) {
    throw new Error("WEBGL_debug_renderer_info unavailable");
  }
  if (!GPU.names.some((name) => unmaskedRenderer.toUpperCase().includes(name))) {
    throw new Error(`Renderer is not the ${GPU.name}: ${unmaskedRenderer}`);
  }
}

// --- PNG encoding (zero external dependencies) ---

const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) {
    c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[n] = c >>> 0;
}

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    c = CRC_TABLE[(c ^ bytes[i]!) & 0xff]! ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(12 + data.length);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, data.length, false);
  out[4] = type.charCodeAt(0);
  out[5] = type.charCodeAt(1);
  out[6] = type.charCodeAt(2);
  out[7] = type.charCodeAt(3);
  out.set(data, 8);
  const crc = crc32(out.subarray(4, 8 + data.length));
  dv.setUint32(8 + data.length, crc, false);
  return out;
}

/** Encodes top-to-bottom RGBA8 pixels as a lossless PNG. */
export function encodePng(width: number, height: number, rgba: Uint8Array): Uint8Array {
  const stride = width * 4;
  const raw = new Uint8Array(height * (stride + 1));
  for (let y = 0; y < height; y++) {
    const dst = y * (stride + 1);
    raw[dst] = 0; // Filter: None
    raw.set(rgba.subarray(y * stride, (y + 1) * stride), dst + 1);
  }
  const idat = deflateSync(raw, { level: 6 });

  const ihdr = new Uint8Array(13);
  const dv = new DataView(ihdr.buffer);
  dv.setUint32(0, width, false);
  dv.setUint32(4, height, false);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const sig = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]);
  const c1 = pngChunk("IHDR", ihdr);
  const c2 = pngChunk("IDAT", idat);
  const c3 = pngChunk("IEND", new Uint8Array(0));
  const out = new Uint8Array(sig.length + c1.length + c2.length + c3.length);
  let off = 0;
  out.set(sig, off); off += sig.length;
  out.set(c1, off); off += c1.length;
  out.set(c2, off); off += c2.length;
  out.set(c3, off);
  return out;
}

/** Joins `left` (Veron) and `right` (Browser) side by side with a 2px dark divider. */
export function sideBySideRgba(
  width: number,
  height: number,
  left: Uint8Array,
  right: Uint8Array,
): { width: number; height: number; rgba: Uint8Array } {
  const gap = 2;
  const outW = width * 2 + gap;
  const rgba = new Uint8Array(outW * height * 4);
  const rowIn = width * 4;
  const rowOut = outW * 4;
  for (let y = 0; y < height; y++) {
    const dst = y * rowOut;
    rgba.set(left.subarray(y * rowIn, (y + 1) * rowIn), dst);
    for (let g = 0; g < gap; g++) {
      const p = dst + rowIn + g * 4;
      rgba[p] = 255; rgba[p + 1] = 255; rgba[p + 2] = 255; rgba[p + 3] = 255;
    }
    rgba.set(right.subarray(y * rowIn, (y + 1) * rowIn), dst + rowIn + gap * 4);
  }
  return { width: outW, height, rgba };
}

/** Downscales RGBA8 by box averaging into a target rectangle. */
export function blitScaled(
  src: Uint8Array,
  srcW: number,
  srcH: number,
  dst: Uint8Array,
  dstW: number,
  dx: number,
  dy: number,
  tw: number,
  th: number,
): void {
  for (let y = 0; y < th; y++) {
    const sy0 = Math.floor((y * srcH) / th);
    const sy1 = Math.max(sy0 + 1, Math.floor(((y + 1) * srcH) / th));
    for (let x = 0; x < tw; x++) {
      const sx0 = Math.floor((x * srcW) / tw);
      const sx1 = Math.max(sx0 + 1, Math.floor(((x + 1) * srcW) / tw));
      let r = 0, g = 0, b = 0, cnt = 0;
      for (let sy = sy0; sy < sy1; sy++) {
        for (let sx = sx0; sx < sx1; sx++) {
          const i = (sy * srcW + sx) * 4;
          r += src[i]!;
          g += src[i + 1]!;
          b += src[i + 2]!;
          cnt++;
        }
      }
      const o = ((dy + y) * dstW + (dx + x)) * 4;
      dst[o] = Math.round(r / cnt);
      dst[o + 1] = Math.round(g / cnt);
      dst[o + 2] = Math.round(b / cnt);
      dst[o + 3] = 255;
    }
  }
}

export interface ImageMetrics {
  mae: number;
  maxDiff: number;
  ssim: number;
}

/**
 * Computes RGB mean absolute error (in 0..255), max channel diff, and mean
 * 8x8 windowed SSIM (Wang et al. C1=(0.01*255)^2, C2=(0.03*255)^2) across R/G/B.
 */
export function compareImages(
  width: number,
  height: number,
  a: Uint8Array,
  b: Uint8Array,
): ImageMetrics {
  const n = width * height;
  let sumAbs = 0;
  let maxDiff = 0;
  for (let i = 0; i < n; i++) {
    const p = i * 4;
    const dr = Math.abs(a[p]! - b[p]!);
    const dg = Math.abs(a[p + 1]! - b[p + 1]!);
    const db = Math.abs(a[p + 2]! - b[p + 2]!);
    sumAbs += dr + dg + db;
    const m = dr > dg ? (dr > db ? dr : db) : (dg > db ? dg : db);
    if (m > maxDiff) maxDiff = m;
  }
  const mae = sumAbs / (n * 3);

  // 8x8 block-strided (stride 4) SSIM over R, G, B.
  const win = 8;
  const step = 4;
  const c1 = (0.01 * 255) ** 2;
  const c2 = (0.03 * 255) ** 2;
  const invN = 1 / (win * win);
  let ssimSum = 0;
  let winCount = 0;

  for (let y = 0; y <= height - win; y += step) {
    for (let x = 0; x <= width - win; x += step) {
      for (let ch = 0; ch < 3; ch++) {
        let sa = 0, sb = 0, sa2 = 0, sb2 = 0, sab = 0;
        for (let wy = 0; wy < win; wy++) {
          const row = ((y + wy) * width + x) * 4 + ch;
          for (let wx = 0; wx < win; wx++) {
            const va = a[row + wx * 4]!;
            const vb = b[row + wx * 4]!;
            sa += va;
            sb += vb;
            sa2 += va * va;
            sb2 += vb * vb;
            sab += va * vb;
          }
        }
        const ma = sa * invN;
        const mb = sb * invN;
        const va = Math.max(0, sa2 * invN - ma * ma);
        const vb = Math.max(0, sb2 * invN - mb * mb);
        const cov = sab * invN - ma * mb;
        const num = (2 * ma * mb + c1) * (2 * cov + c2);
        const den = (ma * ma + mb * mb + c1) * (va + vb + c2);
        ssimSum += num / den;
        winCount++;
      }
    }
  }
  const ssim = winCount > 0 ? ssimSum / winCount : 1;
  return { mae, maxDiff, ssim };
}

const WEB_DIR = resolve(import.meta.dir, "..");
/** What the renderer asks for by addresses beside its own, which is at the top. */
export function rendererFile(pathname: string): Response | null {
  const folder = pathname.startsWith("/rooms/") ? resolve(WEB_DIR, "..") : WEB_DIR;
  if (!/^\/(rooms|assets|generated)\/[\w./-]+$/.test(pathname) || pathname.includes("..")) return null;
  return new Response(Bun.file(join(folder, pathname)), {
    headers: { "content-type": "application/octet-stream" },
  });
}
/** The files a room is made of, but for the renderer itself. */
export function roomFiles(world: string): string[] {
  const room = world === "Lake" ? "cabin" : world === "WavePool" ? "wave-pool" : world.toLowerCase();
  const all = (folder: string) =>
    [...new Bun.Glob("*.avif").scanSync(join(WEB_DIR, "assets", folder))].map((f) => join(WEB_DIR, "assets", folder, f));
  // Its own prints are among its own files.
  const materials = (layers: number[]) =>
    layers.filter((l) => l < MATERIALS.length).flatMap((l) => ["", "-relief"].map((kind) => join(WEB_DIR, "assets/materials", `${MATERIALS[l]}${kind}.avif`)));
  const mesh = join(WEB_DIR, "../rooms", room, "mesh.gz");
  const { layers } = readMesh(new Uint8Array(Bun.gunzipSync(readFileSync(mesh))).buffer);
  const own = [mesh, ...all(`rooms/${room}`)];
  if (world === "WavePool") own.push(join(WEB_DIR, "generated/items.bin"), join(WEB_DIR, "assets/rooms/ripples.avif"));
  if (world !== "Lake") return [...own, ...materials(layers)];
  const both = [...new Set([...lakeMade, ...layers])];
  return [join(WEB_DIR, "generated/lake.bin"), ...all("land"), ...own, ...materials(both)];
}
